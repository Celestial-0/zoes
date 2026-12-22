package orchhost

import (
	"cmp"
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"path"
	"pocketd/internal/hosts"
	"pocketd/internal/launch"
	"pocketd/internal/machinepolicy"
	"slices"
	"strings"
	"sync"
	"time"

	sessionmove "pocketd/internal/move"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/sharework"
	"pocketd/internal/sysstat"
)

type TaskRuntime interface {
	Host(context.Context, string) (*sessionmove.Host, error)
	Source(context.Context, string) (sessionmove.Source, error)
	Projects(context.Context, string) ([]string, error)
	Name(string) (string, bool)
	Reading(context.Context, string, string) (sysstat.Stats, bool, error)
}

type taskTransfer struct {
	SourceMachine, SourceProject, Machine, Name string
	ChildID                                     string
	Pack                                        sessionmove.Pack
	Placed                                      sessionmove.Placed
}

func (h *Host) taskProject(ctx context.Context, source sessionmove.Source, id, hint string) (string, error) {
	if id == source.Machine {
		return source.Project, nil
	}
	projects, err := h.TaskRuntime.Projects(ctx, id)
	if err != nil {
		return "", err
	}
	for _, p := range projects {
		if hint != "" && (p == hint || path.Base(p) == hint) || hint == "" && path.Base(p) == path.Base(source.Project) {
			return p, nil
		}
	}
	return "", errors.New("The caller's project is missing on that machine")
}

func (h *Host) taskMachineIDs(p orch.LaunchPayload) []string {
	ids := []string{""}
	if h.Hosts != nil {
		for _, host := range h.Hosts.List() {
			if p.Env == "auto" && host.Link.State != hosts.StateOnline {
				continue
			}
			ids = append(ids, host.ID)
		}
	}
	return slices.DeleteFunc(ids, func(id string) bool { return p.Env != "auto" && p.Env != id })
}

func (h *Host) taskMachines(ctx context.Context, p orch.LaunchPayload, source sessionmove.Source) ([]sharework.Machine, error) {
	var out []sharework.Machine
	for _, id := range h.taskMachineIDs(p) {
		m, reading, ok, err := h.taskMachine(ctx, p, source, id)
		if err != nil {
			return nil, err
		}
		if ok && (p.RequiresOS == "" || sharework.OS(reading) == p.RequiresOS) {
			out = append(out, m)
		}
	}
	return out, nil
}

func (h *Host) taskMachine(ctx context.Context, p orch.LaunchPayload, source sessionmove.Source, id string) (m sharework.Machine, reading sysstat.Stats, ok bool, err error) {
	policy, err := h.Policy.Get(id)
	if err != nil {
		return m, reading, false, err
	}
	allowed := id == source.Machine || policy.AgentsFromOthers != "nothing"
	if !allowed {
		return m, reading, false, nil
	}
	reading, signed, err := h.TaskRuntime.Reading(ctx, id, p.Agent)
	if err != nil {
		if p.Env != "auto" {
			return m, reading, false, err
		}
		return m, reading, false, nil
	}
	settings, err := h.Tasks.Get(id, reading.Mem.Total)
	if err != nil {
		return m, reading, false, err
	}
	_, projectErr := h.taskProject(ctx, source, id, p.HostProject)
	if projectErr != nil && p.Env != "auto" {
		name, _ := h.TaskRuntime.Name(id)
		return m, reading, false, fmt.Errorf("%s has no project %q: %w", name, cmp.Or(p.HostProject, source.Summary.Project), projectErr)
	}
	var used uint64
	for _, part := range reading.Mem.Parts {
		if !part.Cache {
			used += part.Bytes
		}
	}
	agents := h.Registry.List()
	if id != "" {
		raw, err := h.Hosts.Call(ctx, id, "agent.list", map[string]any{"type": "agent.list"})
		if err != nil {
			return m, reading, false, nil
		}
		var list proto.AgentList
		if err = json.Unmarshal(raw, &list); err != nil {
			return m, reading, false, nil
		}
		agents = list.Agents
	}
	running, err := h.Tasks.Unreserved(id, agents)
	if err != nil {
		return m, reading, false, err
	}
	m = sharework.Machine{ID: id, Online: true, Allowed: allowed, SignedIn: signed || p.Env != "auto", Project: projectErr == nil, HighPressure: reading.Mem.Pressure == "high", Free: reading.Mem.Total - min(used, reading.Mem.Total), CPU: h.Tasks.Observe(id, reading), Limit: settings.Limit, Running: running}
	return m, reading, true, nil
}

func (h *Host) launchTask(ctx context.Context, e orch.Effect, p orch.LaunchPayload) (map[string]any, error) {
	if h.hasDirectTarget(p.Env) {
		return h.launchLinkedTask(ctx, p)
	}
	if p.Env != "" && h.Tasks.HasBridge() {
		ctx, cancel := context.WithCancel(ctx)
		h.taskCancels.Store(p.TaskID, cancel)
		defer func() { h.taskCancels.Delete(p.TaskID); cancel() }()
		tasks, err := h.engine.Store().Delegations(`task_id=?`, p.TaskID)
		if err != nil {
			return nil, err
		}
		if len(tasks) > 0 && tasks[0].Terminal() {
			return nil, context.Canceled
		}
		result, err := h.Tasks.Relay(ctx, proto.TaskRequest{Type: "task.request", RequestID: p.TaskID, Caller: p.Parent, MachineID: p.Env, ProjectID: p.HostProject, Agent: p.Agent, Model: p.Model, Effort: p.Effort, Title: p.Title, Brief: p.Prompt, OS: p.RequiresOS})
		if err != nil {
			return nil, err
		}
		return map[string]any{"relayed": true, "status": orch.TaskCompleted, "summary": result.Summary, "resultBranch": result.Branch, "access": result.Access, "environmentId": result.MachineID, "machineName": result.MachineName}, nil
	}
	source, err := h.TaskRuntime.Source(ctx, p.Parent)
	if err != nil && p.FromBot && p.Env == "" {
		// A bot's chat runs in the bot's own folder, outside every project; its worker names the project it works in.
		source, err = sessionmove.Source{Project: p.Project}, nil
	}
	if err != nil {
		return nil, err
	}
	machine, err := h.Tasks.Acquire(ctx, p.TaskID, p.Env, source.Machine, func(ctx context.Context) ([]sharework.Machine, error) { return h.taskMachines(ctx, p, source) })
	if errors.Is(err, sharework.ErrNoMachine) && p.RequiresOS != "" {
		return nil, fmt.Errorf("No %s machine can take this task", osLabel(p.RequiresOS))
	}
	if err != nil {
		return nil, err
	}
	launched := false
	defer func() {
		if !launched && ctx.Err() == nil {
			_ = h.Tasks.Release(p.TaskID)
		}
	}()
	if p.Env == "" && source.Machine == "" {
		bot, err := h.bot(p)
		if err != nil {
			return nil, err
		}
		result, err := h.launch(e, p, bot)
		if err == nil {
			launched = true
			child, _ := result["childId"].(string)
			err = h.Tasks.Save(p.TaskID, taskTransfer{ChildID: child})
		}
		return result, err
	}
	project, err := h.taskProject(ctx, source, machine, p.HostProject)
	if err != nil {
		return nil, err
	}
	name, ok := h.TaskRuntime.Name(machine)
	if !ok {
		return nil, errors.New("That machine isn't linked")
	}
	access := p.Access
	if machine != source.Machine {
		access, _, err = h.Policy.AuthorizeBy(ctx, proto.MachineRequest{MachineID: machine, MachineName: name, Action: "run", Title: p.Title, ProjectID: taskProjectGrant(source), ProjectName: source.Summary.Project, Access: access, Worktree: true}, p.Parent)
		if err != nil {
			return nil, err
		}
	}
	src, err := h.TaskRuntime.Host(ctx, source.Machine)
	if err != nil {
		return nil, err
	}
	dst, err := h.TaskRuntime.Host(ctx, machine)
	if err != nil {
		return nil, err
	}
	pack, err := sessionmove.PackFor(src, source.Summary.Cwd, dst, project, p.TaskID)
	if err != nil {
		return nil, fmt.Errorf("Pack caller's code: %w", err)
	}
	if len(pack.Bundle) > sessionmove.LargeTaskBundle && machine != source.Machine {
		access, _, err = h.Policy.AuthorizeBy(ctx, proto.MachineRequest{MachineID: machine, MachineName: name, Action: "send", Title: p.Title, ProjectID: taskProjectGrant(source), ProjectName: source.Summary.Project, Access: access, Worktree: true, Bytes: int64(len(pack.Bundle)), Files: pack.Files}, p.Parent)
		if err != nil {
			return nil, err
		}
	}
	if machine != source.Machine {
		policy, err := h.Policy.Get(machine)
		if err != nil {
			return nil, err
		}
		if policy.AgentsFromOthers == "nothing" {
			return nil, errors.New("That machine isn't available to agents")
		}
		access = machinepolicy.Ceiling(policy.HighestAccess, access)
	}
	access, _, err = orch.Access(access, AgentInfo(p.Agent))
	if err != nil {
		return nil, err
	}
	placed, err := sessionmove.PlaceTask(dst, project, p.TaskID, pack)
	if err != nil {
		return nil, err
	}
	pack.Bundle = nil
	transfer := taskTransfer{SourceMachine: source.Machine, SourceProject: source.Project, Machine: machine, Name: cmp.Or(taskName(p.Title), p.TaskID), Pack: pack, Placed: placed}
	if err = h.Tasks.Save(p.TaskID, transfer); err != nil {
		return nil, err
	}
	p.Env, p.HostProject, p.Checkout, p.Worktree, p.Access = machine, project, "existing_worktree", placed.Path, access
	p.Project, p.Cwd = project, project
	var result map[string]any
	if machine == "" {
		result, err = h.launch(e, p, nil)
	} else {
		result, err = h.launchOn(ctx, e, p)
	}
	if err != nil {
		sessionmove.Undo(dst, placed)
		return nil, err
	}
	result["environmentId"], result["machineName"], result["access"] = machine, name, access
	transfer.ChildID, _ = result["childId"].(string)
	if err := h.Tasks.Save(p.TaskID, transfer); err != nil {
		return nil, err
	}
	launched = true
	return result, nil
}

func taskName(title string) string {
	name := launch.Slug(title)
	return strings.Trim(name[:min(len(name), 60)], "-")
}

func (h *Host) FinishTask(ctx context.Context, t orch.Delegation) (string, error) {
	if h.Tasks == nil {
		return "", nil
	}
	var saved taskTransfer
	if err := h.Tasks.Load(t.TaskID, &saved); err != nil {
		if errors.Is(err, sql.ErrNoRows) {
			return "", nil
		}
		return "", err
	}
	defer h.Tasks.Release(t.TaskID)
	if saved.Placed.Path == "" {
		return "", nil
	}
	src, err := h.TaskRuntime.Host(ctx, saved.SourceMachine)
	if err != nil {
		return "", err
	}
	dst, err := h.TaskRuntime.Host(ctx, saved.Machine)
	if err != nil {
		return "", err
	}
	branch, err := sessionmove.ReturnTask(src, saved.SourceProject, dst, saved.Placed, saved.Pack, saved.Name, t.TaskID)
	if err == nil {
		saved.Placed = sessionmove.Placed{}
		err = h.Tasks.Save(t.TaskID, saved)
	}
	return branch, err
}

func (h *Host) SharesTasks() bool { return h.Tasks != nil }

func (h *Host) EndTask(id string) {
	if cancel, ok := h.taskCancels.Load(id); ok {
		cancel.(context.CancelFunc)()
	}
	_ = h.Tasks.Release(id)
}

func (h *Host) HostTask(ctx context.Context, host string, r proto.TaskRequest) {
	log.Printf("share-work: host=%q asked_by=%q request=%q", host, r.Caller, r.RequestID)
	result := proto.TaskResult{Type: "task.result", RequestID: r.RequestID}
	defer func() { _ = h.Hosts.Send(ctx, host, map[string]any{"type": "task.result", "result": result}) }()
	settings, err := h.Tasks.Get(host, 0)
	if err != nil || !settings.ThroughMac {
		result.Error = "Tasks through this Mac are off"
		return
	}
	if r.MachineID == "this-mac" {
		r.MachineID = ""
	}
	policy, err := h.Policy.Get(r.MachineID)
	if err != nil || !sharework.HostMayRequest(settings.ThroughMac, policy.AgentsFromOthers) {
		result.Error = "That machine isn't available to agents"
		return
	}
	caller := hosts.Tag(host, r.Caller)
	source, ok := h.Hosts.Summary(caller)
	if !ok || strings.TrimSpace(r.Brief) == "" || len(r.Brief) > 400000 || !AgentInfo(r.Agent).Known || !sharework.KnownOS(r.OS) {
		result.Error = "Invalid host task request"
		return
	}
	id := "through-" + host + "-" + r.RequestID
	p := orch.LaunchPayload{TaskID: id, Parent: caller, Agent: r.Agent, Model: r.Model, Effort: r.Effort, Access: source.Access, Prompt: r.Brief, Title: r.Title, Env: r.MachineID, HostProject: r.ProjectID, RequiresOS: r.OS, Chat: true, Checkout: "worktree", Project: source.Project, Cwd: source.Cwd}
	h.runHostTask(ctx, p, &result)
}

func (h *Host) runHostTask(ctx context.Context, p orch.LaunchPayload, result *proto.TaskResult) {
	id := p.TaskID
	defer h.Tasks.Release(id)
	launched, err := h.launchTask(ctx, orch.Effect{}, p)
	if err != nil {
		result.Error = err.Error()
		return
	}
	result.MachineID, _ = launched["environmentId"].(string)
	result.MachineName, _ = launched["machineName"].(string)
	child, _ := launched["childId"].(string)
	defer func() {
		if ctx.Err() != nil {
			if _, err := h.Run(context.WithoutCancel(ctx), orch.Effect{Kind: orch.EffInterrupt, Lane: child}); err != nil {
				log.Printf("share-work: interrupt cancelled task %q: %v", id, err)
			}
		}
	}()
	if a, err := h.Registry.Get(child); err == nil {
		began(ctx, a, 0)
	}
	h.waitHostTask(ctx, id, child, result)
}

func (h *Host) waitHostTask(ctx context.Context, id, child string, result *proto.TaskResult) {
	ticker := time.NewTicker(100 * time.Millisecond)
	defer ticker.Stop()
	for {
		if ctx.Err() != nil {
			result.Error = ctx.Err().Error()
			return
		}
		s, ok := h.Summary(child)
		if ok && s.Status != "working" && s.Status != "needsYou" {
			result.Access = s.Access
			for _, item := range h.Items(child) {
				if item.Kind == "assistant" {
					result.Summary = item.Text
				}
			}
			branch, err := h.FinishTask(ctx, orch.Delegation{TaskID: id})
			result.Branch = branch
			if err != nil {
				result.Error = err.Error()
			}
			if s.Failed {
				result.Error = cmp.Or(s.Error, result.Error, "The destination task failed")
			}
			return
		}
		select {
		case <-ctx.Done():
			result.Error = ctx.Err().Error()
			return
		case <-ticker.C:
		}
	}
}

func (h *Host) CheckTaskTarget(id string) error {
	if h.hasDirectTarget(id) {
		return nil
	}
	if h.Tasks == nil {
		return nil
	}
	if id == "" || id == "auto" || id == "this-mac" || h.Tasks.HasBridge() {
		return nil
	}
	if h.Envs != nil {
		for _, e := range h.Envs.List() {
			if e.ID != id {
				continue
			}
			if e.State == "online" || e.State == "asleep" || e.State == "waking" {
				return nil
			}
			return &orch.Failure{Code: orch.CodeUnavailable, Message: fmt.Sprintf("%s isn't online (%s): %s", e.Label, e.State, cmp.Or(e.Error, "it's connecting"))}
		}
	}
	return &orch.Failure{Code: orch.CodeNotFound, Message: "No linked host " + id}
}

func taskProjectGrant(source sessionmove.Source) string {
	id := source.Summary.ProjectID
	if id != "" && source.Machine != "" {
		return "host:" + source.Machine + ":" + id
	}
	return id
}

func (h *Host) CancelledTaskClosed(session string) {
	tasks, err := h.engine.Store().Delegations(`child_id=? AND status='cancelled'`, session)
	if err != nil {
		log.Printf("share-work: closed task: %v", err)
		return
	}
	for _, task := range tasks {
		if _, err := h.FinishTask(context.Background(), task); err != nil {
			log.Printf("share-work: return cancelled task %q: %v", task.TaskID, err)
		}
	}
}

func (h *Host) CheckTaskFollowUp(cmd orch.Command) error {
	if h.Tasks == nil {
		return nil
	}
	child := cmd.Session
	var tasks []orch.Delegation
	var err error
	switch cmd.Kind {
	case orch.CmdMessageSend:
		if h.engine != nil {
			tasks, err = h.engine.Store().Delegations(`child_id=? ORDER BY created_at DESC, rowid DESC LIMIT 1`, child)
		}
	case orch.CmdDelegateFollow:
		var p orch.TaskPayload
		if err := json.Unmarshal(cmd.Payload, &p); err != nil {
			return err
		}
		tasks, err = h.engine.Store().Delegations(`task_id=?`, p.TaskID)
	default:
		return nil
	}
	if err != nil {
		return err
	}
	var saved taskTransfer
	if len(tasks) > 0 {
		err = h.Tasks.Load(tasks[0].TaskID, &saved)
	} else {
		err = h.Tasks.LoadChild(child, &saved)
	}
	if err != nil {
		if errors.Is(err, sql.ErrNoRows) {
			return nil
		}
		return err
	}
	if saved.SourceProject != "" && saved.Placed.Path == "" {
		name := ""
		if len(tasks) > 0 {
			name = tasks[0].MachineName
		}
		if name == "" && h.TaskRuntime != nil {
			name, _ = h.TaskRuntime.Name(saved.Machine)
		}
		return &orch.Failure{Code: orch.CodeConflict, Message: fmt.Sprintf("Its worktree on %s was removed when its result came back. Send a new task.", cmp.Or(name, saved.Machine, "this Mac"))}
	}
	return nil
}

func osLabel(os string) string {
	if os == sharework.MacOS {
		return "macOS"
	}
	return "Linux"
}

// Machines lists none on a host that relays its tasks through the Mac, which places them from its own list.
func (h *Host) Machines(ctx context.Context, caller, agent string) []sharework.MachineInfo {
	if h.Tasks == nil || h.Tasks.HasBridge() {
		return nil
	}
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	source, err := h.TaskRuntime.Source(ctx, caller)
	if err != nil {
		return nil
	}
	p := orch.LaunchPayload{Env: "auto", Agent: agent}
	ids := h.taskMachineIDs(p)
	machines := make([]sharework.Machine, len(ids))
	readings := make([]sysstat.Stats, len(ids))
	read := make([]bool, len(ids))
	var wg sync.WaitGroup
	for i, id := range ids {
		wg.Go(func() {
			var err error
			machines[i], readings[i], read[i], err = h.taskMachine(ctx, p, source, id)
			if err != nil {
				log.Printf("share-work: read machine %q for the list: %v", id, err)
			}
		})
	}
	done := make(chan struct{})
	go func() { wg.Wait(); close(done) }()
	// Reading this Mac's own stats takes no context, so the deadline holds only by not waiting for it.
	select {
	case <-done:
	case <-ctx.Done():
		return nil
	}
	machines, err = h.Tasks.WithPlaced(machines)
	if err != nil {
		log.Printf("share-work: count placed tasks for the list: %v", err)
		return nil
	}
	var out []sharework.MachineInfo
	for i, m := range machines {
		if read[i] {
			name, _ := h.TaskRuntime.Name(m.ID)
			out = append(out, sharework.Info(m, readings[i], name, m.ID == source.Machine))
		}
	}
	return out
}
