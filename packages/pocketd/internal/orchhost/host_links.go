package orchhost

import (
	"cmp"
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"errors"
	"log"
	"path"
	"strings"
	"sync"
	"time"

	"pocketd/internal/hostlink"
	"pocketd/internal/machinepolicy"
	sessionmove "pocketd/internal/move"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/sharework"
)

type linkedTask struct {
	Project, Caller, Access, Child string
	Initial                        sessionmove.Pack
	Placed                         sessionmove.Placed
	Have                           []string
	Result                         *hostlink.Reply
}

func linkTaskID(link, task string) string {
	sum := sha256.Sum256([]byte(link + ":" + task))
	return "link-" + hex.EncodeToString(sum[:16])
}

func (h *Host) linkAccess(ctx context.Context, link hostlink.Record, caller, project, title, access string) (string, error) {
	if h.Policy == nil {
		return "", errors.New("Machine policy isn't available")
	}
	projects := h.Projects.Load()
	return h.Policy.Authorize(ctx, proto.MachineRequest{MachineID: link.SourceID, MachineName: cmp.Or(link.TargetName, link.TargetID), Action: "run", Title: title, ProjectID: projects.Repos[project].ID, ProjectName: projects.Name(project), Access: access, Worktree: true}, "link:"+link.ID+":"+caller)
}

func (h *Host) LinkTask(ctx context.Context, link hostlink.Record, r hostlink.Request) (hostlink.Reply, error) {
	id := linkTaskID(link.ID, r.TaskID)
	lock, _ := h.linkLocks.LoadOrStore(id, &sync.Mutex{})
	lock.(*sync.Mutex).Lock()
	defer lock.(*sync.Mutex).Unlock()
	if err := ctx.Err(); err != nil {
		return hostlink.Reply{}, err
	}
	var saved linkedTask
	err := h.Links.LoadTask(link.ID, r.TaskID, &saved)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return hostlink.Reply{}, err
	}
	if r.Verb != "start" && err != nil {
		return hostlink.Reply{}, errors.New("That task doesn't belong to this link")
	}
	if r.Verb == "start" && saved.Child == "" {
		if r.Task == nil || !hostlink.ValidID(r.Task.Caller) || strings.TrimSpace(r.Task.Brief) == "" || len(r.Task.Brief) > 400000 || !AgentInfo(r.Task.Agent).Known || h.Projects == nil {
			return hostlink.Reply{}, errors.New("invalid linked task")
		}
		project, ok := projectPath(h.Projects.Load(), r.Task.ProjectID, "")
		if !ok {
			return hostlink.Reply{}, errors.New("The caller's project is missing on this host")
		}
		before, err := h.Policy.Get(link.SourceID)
		if err != nil {
			return hostlink.Reply{}, err
		}
		if before.AgentsFromOthers == "nothing" || before.AgentsFromOthers == "ask" && !h.Policy.HasClient() {
			return hostlink.Reply{}, errors.New("That host needs the owner's permission to run tasks here")
		}
		local, err := h.TaskRuntime.Host(ctx, "")
		if err != nil {
			return hostlink.Reply{}, err
		}
		if len(r.Pack) == 0 {
			heads, err := sessionmove.TaskHeads(local, project)
			return hostlink.Reply{Have: heads}, err
		}
		access, err := h.linkAccess(ctx, link, r.Task.Caller, project, r.Task.Title, r.Access)
		if err != nil {
			return hostlink.Reply{}, err
		}
		var pack sessionmove.Pack
		if err := json.Unmarshal(r.Pack, &pack); err != nil {
			return hostlink.Reply{}, err
		}
		if len(pack.Bundle) > sessionmove.LargeTaskBundle {
			projects := h.Projects.Load()
			access, err = h.Policy.Authorize(ctx, proto.MachineRequest{MachineID: link.SourceID, MachineName: cmp.Or(link.TargetName, link.TargetID), Action: "send", Title: r.Task.Title, ProjectID: projects.Repos[project].ID, ProjectName: projects.Name(project), Access: access, Worktree: true, Bytes: int64(len(pack.Bundle)), Files: pack.Files}, "link:"+link.ID+":"+r.Task.Caller)
			if err != nil {
				return hostlink.Reply{}, err
			}
		}
		access, _, err = orch.Access(access, AgentInfo(r.Task.Agent))
		if err != nil {
			return hostlink.Reply{}, err
		}
		started := false
		defer func() {
			if !started {
				_ = h.Tasks.Release(id)
			}
		}()
		if _, err := h.Tasks.Acquire(ctx, id, "", "", func(ctx context.Context) ([]sharework.Machine, error) {
			reading, _, err := h.TaskRuntime.Reading(ctx, "", r.Task.Agent)
			if err != nil {
				return nil, err
			}
			settings, err := h.Tasks.Get("", reading.Mem.Total)
			if err != nil {
				return nil, err
			}
			running, err := h.Tasks.Unreserved("", h.Registry.List())
			return []sharework.Machine{{Online: true, Allowed: true, SignedIn: true, Project: true, HighPressure: reading.Mem.Pressure == "high", Free: reading.Mem.Total, Limit: settings.Limit, Running: running}}, err
		}); err != nil {
			return hostlink.Reply{}, err
		}
		if _, err := h.Links.Check(link.ID); err != nil {
			return hostlink.Reply{}, err
		}
		if err := ctx.Err(); err != nil {
			return hostlink.Reply{}, err
		}
		current, err := h.Policy.Get(link.SourceID)
		if err != nil {
			return hostlink.Reply{}, err
		}
		if current.AgentsFromOthers != before.AgentsFromOthers {
			access, err = h.linkAccess(ctx, link, r.Task.Caller, project, r.Task.Title, access)
			if err != nil {
				return hostlink.Reply{}, err
			}
		}
		access = machinepolicy.Ceiling(current.HighestAccess, access)
		placed, err := sessionmove.PlaceTask(local, project, id, pack)
		if err != nil {
			return hostlink.Reply{}, err
		}
		p := orch.LaunchPayload{TaskID: id, Agent: r.Task.Agent, Model: r.Task.Model, Effort: r.Task.Effort, Access: access, Title: r.Task.Title, Prompt: r.Task.Brief, Chat: true, Checkout: "existing_worktree", Worktree: placed.Path, Project: project, Cwd: project}
		if err := ctx.Err(); err != nil {
			sessionmove.Undo(local, placed)
			return hostlink.Reply{}, err
		}
		var launched map[string]any
		err = h.Links.Guard(ctx, link.ID, func() error {
			policy, err := h.Policy.Get(link.SourceID)
			if err != nil {
				return err
			}
			if policy.AgentsFromOthers != current.AgentsFromOthers {
				return errors.New("Machine policy changed; send the task again")
			}
			p.Access = machinepolicy.Ceiling(policy.HighestAccess, p.Access)
			if _, _, err := orch.Access(p.Access, AgentInfo(p.Agent)); err != nil {
				return err
			}
			launched, err = h.launch(orch.Effect{}, p, nil)
			return err
		})
		if err != nil {
			sessionmove.Undo(local, placed)
			return hostlink.Reply{}, err
		}
		child, _ := launched["childId"].(string)
		pack.Bundle = nil
		saved = linkedTask{Project: project, Caller: r.Task.Caller, Access: p.Access, Child: child, Initial: pack, Placed: placed, Have: r.Have}
		if err := h.Links.SaveTask(link.ID, r.TaskID, saved); err != nil {
			return hostlink.Reply{}, err
		}
		if err := h.Tasks.Save(id, taskTransfer{ChildID: child}); err != nil {
			return hostlink.Reply{}, err
		}
		started = true
		if a, err := h.Registry.Get(child); err == nil {
			began(ctx, a, 0)
		}
		go h.waitHostTask(context.Background(), id, child, new(proto.TaskResult))
		return hostlink.Reply{}, nil
	}
	policy, err := h.Policy.Get(link.SourceID)
	if err != nil {
		return hostlink.Reply{}, err
	}
	if policy.AgentsFromOthers == "nothing" {
		return hostlink.Reply{}, errors.New("That host can't use tasks here")
	}
	if r.Verb == "cancel" {
		_, err := h.Run(ctx, orch.Effect{Kind: orch.EffInterrupt, Lane: saved.Child})
		if err == nil {
			go h.finishCancelledLinkedTask(link.ID, r.TaskID, saved.Child)
		}
		return hostlink.Reply{}, err
	}
	if saved.Result != nil {
		if r.Received && saved.Placed.Path != "" {
			if err := h.finishLinkedTask(ctx, link.ID, r.TaskID, &saved); err != nil {
				return hostlink.Reply{}, err
			}
		}
		return *saved.Result, nil
	}
	a, err := h.Registry.Get(saved.Child)
	if err != nil {
		return hostlink.Reply{}, errors.New("The linked task ended before its result was saved")
	}
	summary := a.Summary()
	if summary.Status == "working" || summary.Status == "needsYou" {
		return hostlink.Reply{}, nil
	}
	reply := hostlink.Reply{Done: true, Result: proto.TaskResult{Type: "task.result", RequestID: r.TaskID, MachineID: link.TargetID, MachineName: cmp.Or(link.TargetName, link.TargetID), Access: saved.Access}}
	for _, item := range h.Items(saved.Child) {
		if item.Kind == "assistant" {
			reply.Result.Summary = item.Text
		}
	}
	if summary.Failed {
		reply.Result.Error = cmp.Or(summary.Error, "The linked task failed")
	}
	local, err := h.TaskRuntime.Host(ctx, "")
	if err != nil {
		return hostlink.Reply{}, err
	}
	pack, changed, err := sessionmove.TaskResult(local, saved.Placed, saved.Initial, saved.Have, id)
	if err != nil {
		return hostlink.Reply{}, err
	}
	if changed {
		reply.Pack, err = json.Marshal(pack)
		if err != nil {
			return reply, err
		}
	}
	saved.Result = &reply
	if err := h.Links.SaveTask(link.ID, r.TaskID, saved); err != nil {
		return hostlink.Reply{}, err
	}
	_ = h.Tasks.Release(id)
	return reply, nil
}

func (h *Host) finishLinkedTask(ctx context.Context, link, task string, saved *linkedTask) error {
	local, err := h.TaskRuntime.Host(ctx, "")
	if err != nil {
		return err
	}
	sessionmove.Undo(local, saved.Placed)
	saved.Placed = sessionmove.Placed{}
	if saved.Result != nil {
		saved.Result.Pack = nil
	}
	return h.Links.SaveTask(link, task, saved)
}

func (h *Host) finishCancelledLinkedTask(link, task, child string) {
	ctx := context.Background()
	id := linkTaskID(link, task)
	h.waitHostTask(ctx, id, child, new(proto.TaskResult))
	lock, _ := h.linkLocks.LoadOrStore(id, &sync.Mutex{})
	lock.(*sync.Mutex).Lock()
	defer lock.(*sync.Mutex).Unlock()
	var saved linkedTask
	if err := h.Links.LoadTask(link, task, &saved); err != nil {
		log.Printf("host-link: load cancelled task %q: %v", task, err)
		return
	}
	if saved.Placed.Path == "" {
		return
	}
	saved.Result = &hostlink.Reply{Done: true, Result: proto.TaskResult{Error: "The linked task was cancelled"}}
	if err := h.finishLinkedTask(ctx, link, task, &saved); err != nil {
		log.Printf("host-link: finish cancelled task %q: %v", task, err)
	}
}

func (h *Host) hasDirectTarget(target string) bool {
	if h.Links == nil {
		return false
	}
	_, err := h.Links.Outbound(target)
	return err == nil
}

func (h *Host) launchLinkedTask(ctx context.Context, p orch.LaunchPayload) (map[string]any, error) {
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
	link, err := h.Links.Outbound(p.Env)
	if err != nil {
		return nil, err
	}
	source, err := h.TaskRuntime.Source(ctx, p.Parent)
	if err != nil {
		return nil, err
	}
	local, err := h.TaskRuntime.Host(ctx, "")
	if err != nil {
		return nil, err
	}
	request := hostlink.Request{Verb: "start", TaskID: p.TaskID, Access: source.Summary.Access, Task: &proto.TaskRequest{Caller: p.Parent, ProjectID: cmp.Or(p.HostProject, source.Summary.Project, path.Base(source.Project)), Agent: p.Agent, Model: p.Model, Effort: p.Effort, Title: p.Title, Brief: p.Prompt}}
	followFailed, fetchFailed := false, false
	defer func() {
		if followFailed || ctx.Err() != nil && !fetchFailed {
			stop, cancel := context.WithTimeout(context.Background(), 3*time.Second)
			defer cancel()
			_, _ = h.Links.Call(stop, link, hostlink.Request{Verb: "cancel", TaskID: p.TaskID})
		}
	}()
	ready, err := h.Links.Call(ctx, link, request)
	if err != nil {
		return nil, err
	}
	if !ready.Done {
		pack, err := sessionmove.PackTask(local, source.Summary.Cwd, p.TaskID, ready.Have)
		if err != nil {
			return nil, err
		}
		request.Have, err = sessionmove.TaskHeads(local, source.Project)
		if err != nil {
			return nil, err
		}
		if pack.Wip != "" {
			request.Have = append(request.Have, pack.Wip)
		}
		request.Pack, err = json.Marshal(pack)
		if err != nil {
			return nil, err
		}
		ready, err = h.Links.Call(ctx, link, request)
		if err != nil {
			return nil, err
		}
	}

	timer := time.NewTimer(time.Second)
	defer timer.Stop()
	failures := 0
	for !ready.Done {
		select {
		case <-ctx.Done():
			return nil, ctx.Err()
		case <-timer.C:
		}
		reply, err := h.Links.Call(ctx, link, hostlink.Request{Verb: "follow", TaskID: p.TaskID})
		if err != nil {
			failures++
			if failures == 3 {
				followFailed = true
				return nil, err
			}
		} else {
			ready = reply
			failures = 0
		}
		timer.Reset(time.Second << failures)
	}
	branch := ""
	if len(ready.Pack) > 0 {
		var pack sessionmove.Pack
		if err := json.Unmarshal(ready.Pack, &pack); err != nil {
			fetchFailed = true
			return nil, err
		}
		branch, err = sessionmove.FetchTask(local, source.Project, pack, cmp.Or(taskName(p.Title), p.TaskID), p.TaskID)
		if err != nil {
			fetchFailed = true
			return nil, err
		}
	}
	if _, err := h.Links.Call(ctx, link, hostlink.Request{Verb: "follow", TaskID: p.TaskID, Received: true}); err != nil {
		return nil, err
	}
	if ready.Result.Error != "" {
		return nil, errors.New(ready.Result.Error)
	}
	return map[string]any{"relayed": true, "status": orch.TaskCompleted, "summary": ready.Result.Summary, "resultBranch": branch, "access": ready.Result.Access, "environmentId": p.Env, "machineName": cmp.Or(link.TargetName, link.TargetID)}, nil
}
