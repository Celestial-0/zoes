package main

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"slices"
	"strings"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/config"
	"pocketd/internal/hosts"
	sessionmove "pocketd/internal/move"
	"pocketd/internal/ops"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
	"pocketd/internal/wsserver"
)

type moveRuntime struct {
	checkpoint func() error
	ws         *wsserver.Server
	o          *orchestrator
	env        func() []string
}

func (r moveRuntime) Name(id string) (string, bool) {
	if id == "" {
		return "this Mac", true
	}
	if r.ws.Hosts != nil {
		for _, h := range r.ws.Hosts.Manager.List() {
			if h.ID == id {
				return h.Name, true
			}
		}
	}
	return "", false
}
func (r moveRuntime) Boat(id string) bool {
	if r.ws.Hosts != nil {
		for _, h := range r.ws.Hosts.Manager.List() {
			if h.ID == id {
				return h.Boat != ""
			}
		}
	}
	return false
}
func (r moveRuntime) manager() (*hosts.Manager, error) {
	if r.ws.Hosts == nil {
		return nil, errors.New("That machine isn't linked")
	}
	return r.ws.Hosts.Manager, nil
}
func (r moveRuntime) online(ctx context.Context, id string) (*hosts.Manager, error) {
	hm, err := r.manager()
	if err != nil {
		return nil, err
	}
	deadline := time.Now().Add(time.Minute)
	for {
		for _, h := range hm.List() {
			if h.ID == id && h.Link.State == hosts.StateOnline {
				return hm, nil
			}
		}
		if time.Now().After(deadline) {
			name, _ := r.Name(id)
			return nil, hosts.Offline{Name: name}
		}
		select {
		case <-ctx.Done():
			return nil, ctx.Err()
		case <-time.After(100 * time.Millisecond):
		}
	}
}
func (r moveRuntime) Host(ctx context.Context, id string) (*sessionmove.Host, error) {
	if id == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return nil, err
		}
		return sessionmove.Local(home, config.SharedHome(), r.env), nil
	}
	hm, err := r.online(ctx, id)
	if err != nil {
		return nil, err
	}
	status, err := hm.Operation(ctx, id, ops.Msg{Op: "status"})
	if err != nil {
		return nil, err
	}
	if status.Status != nil && !slices.Contains(status.Status.Caps, proto.CapSessionMove) {
		return nil, errors.New("Update Zoes on this machine before moving a session")
	}
	if status.Status == nil || !sessionmove.ValidPath(status.Status.UserHome) || !sessionmove.ValidPath(status.Status.SharedHome) {
		return nil, errors.New("Invalid machine paths")
	}
	return &sessionmove.Host{Home: status.Status.UserHome, Shared: status.Status.SharedHome, Call: func(m ops.Msg) (ops.Msg, error) { return hm.Operation(ctx, id, m) }}, nil
}
func (r moveRuntime) Source(ctx context.Context, id string) (sessionmove.Source, error) {
	var s proto.AgentSummary
	host, _ := hosts.Untag(id)
	if hosts.Tagged(id) {
		hm, err := r.online(ctx, host)
		if err != nil {
			return sessionmove.Source{}, err
		}
		var ok bool
		if s, ok = hm.Summary(id); !ok {
			s, ok = hm.Heard(ctx, id)
		}
		if !ok {
			return sessionmove.Source{}, errors.New("That session isn't running")
		}
	} else {
		a, err := r.ws.Agents.Get(id)
		if err != nil {
			return sessionmove.Source{}, err
		}
		s = a.Summary()
	}
	projects, err := r.Projects(ctx, host)
	if err != nil {
		return sessionmove.Source{}, err
	}
	project := ""
	for _, p := range projects {
		if s.Cwd == p || strings.HasPrefix(s.Cwd, p+"/") {
			if len(p) > len(project) {
				project = p
			}
		}
	}
	if project == "" {
		h, err := r.Host(ctx, host)
		if err != nil {
			return sessionmove.Source{}, err
		}
		out, err := h.Call(ops.Msg{Op: "exec", Cwd: s.Cwd, Argv: []string{"git", "rev-parse", "--path-format=absolute", "--git-common-dir"}, TimeoutMs: 10000})
		if err != nil {
			return sessionmove.Source{}, err
		}
		if out.Code != 0 {
			return sessionmove.Source{}, errors.New("The session isn't in a git project")
		}
		project = strings.TrimSuffix(strings.TrimSpace(string(out.Stdout)), "/.git")
	}
	name, _ := r.Name(host)
	out := sessionmove.Source{Summary: s, Machine: host, Name: name, Project: project, Asked: s.Recap.Asked, Replied: s.Recap.Said}
	if a, err := r.ws.Agents.Get(id); err == nil {
		items, _ := a.Timeline.Page(0, 500)
		for _, it := range items {
			if it.Kind == "user" {
				out.Asked = it.Text
			}
			if it.Kind == "assistant" {
				out.Replied = it.Text
			}
		}
	}
	return out, nil
}
func (r moveRuntime) Projects(ctx context.Context, id string) ([]string, error) {
	if id == "" {
		return r.ws.Registry.Load().Projects, nil
	}
	hm, err := r.online(ctx, id)
	if err != nil {
		return nil, err
	}
	ps, err := hm.Projects(ctx, id)
	if err != nil {
		return nil, err
	}
	var out []string
	for _, p := range ps {
		out = append(out, p.Path)
	}
	return out, nil
}
func (r moveRuntime) Busy(ctx context.Context, id string) (bool, error) {
	if hosts.Tagged(id) {
		host, agent := hosts.Untag(id)
		hm, err := r.online(ctx, host)
		if err != nil {
			return false, err
		}
		reply, err := hm.Operation(ctx, host, ops.Msg{Op: "session.move.busy", Agent: agent})
		if err != nil || reply.Busy {
			return reply.Busy, err
		}
	}

	var starting bool
	err := r.o.store.DB().QueryRowContext(ctx, `SELECT
        EXISTS (SELECT 1 FROM queue WHERE session_id = ?1 AND state IN ('pending','sending')) OR
        EXISTS (SELECT 1 FROM outbox WHERE session_id = ?1 AND kind = ?2 AND state IN ('pending','running'))`, id, orch.EffTurnStart).Scan(&starting)
	if err != nil || starting {
		return starting, err
	}
	s, err := r.Source(ctx, id)
	if err != nil {
		return false, err
	}
	if s.Summary.Status == "working" || s.Summary.Status == "needsYou" {
		return true, nil
	}
	for _, req := range r.ws.Broker.Open() {
		if req.AgentID == id {
			return true, nil
		}
	}
	tasks, err := r.o.store.Delegations(`parent_id = ? AND status IN ('queued','starting','working')`, id)
	if err != nil {
		return false, err
	}
	if len(tasks) > 0 {
		return true, nil
	}
	if a, err := r.ws.Agents.Get(id); err == nil && len(a.Timeline.Lasting()) > 0 {
		return true, nil
	}

	return false, nil
}
func (r moveRuntime) Interrupt(ctx context.Context, id string) error {
	tasks, err := r.o.store.Delegations(`parent_id = ? AND status IN ('queued','starting','working')`, id)
	if err != nil {
		return err
	}
	for _, t := range tasks {
		if _, err = r.o.engine.DispatchWait(orch.NewCommand("", orch.CmdDelegateCancel, id, orch.TaskPayload{TaskID: t.TaskID}), 30*time.Second); err != nil {
			return err
		}
	}
	if hosts.Tagged(id) {
		host, agent := hosts.Untag(id)
		hm, err := r.online(ctx, host)
		if err != nil {
			return err
		}
		_, err = hm.Operation(ctx, host, ops.Msg{Op: "session.move.stop", Agent: agent})
		return err
	}
	if a, err := r.ws.Agents.Get(id); err == nil {
		if stopper, ok := a.Driver().(agent.TaskStopper); ok {
			for _, call := range a.Timeline.Lasting() {
				task := a.Timeline.TaskOf(call)
				if task == "" {
					continue
				}
				if err = stopper.StopTask(task); err != nil {
					return err
				}
				out := "Stopped"
				a.Record(timeline.Event{Kind: "tool_end", TaskID: task, OK: true, Output: &out})
			}
		}
	}

	_, err = r.o.engine.DispatchWait(orch.NewCommand("", orch.CmdTurnInterrupt, id, nil), 30*time.Second)
	return err
}
func (r moveRuntime) Open(ctx context.Context, machine, key string, spec proto.LaunchSpec) (string, error) {
	id, err := r.open(ctx, machine, key, spec)
	if err != nil {
		return "", err
	}
	return id, r.Checkpoint(ctx, id)
}
func (r moveRuntime) open(ctx context.Context, machine, key string, spec proto.LaunchSpec) (string, error) {
	var existing []proto.AgentSummary
	if machine == "" {
		existing = r.ws.Agents.List()
	} else {
		hm, err := r.online(ctx, machine)
		if err != nil {
			return "", err
		}
		raw, err := hm.Call(ctx, machine, "agent.list", map[string]any{"type": "agent.list"})
		if err != nil {
			return "", err
		}
		var list proto.AgentList
		if err = json.Unmarshal(raw, &list); err != nil {
			return "", err
		}
		existing = list.Agents
	}
	for _, a := range existing {
		if a.Cwd == spec.Checkout.Worktree && a.Provider == spec.Provider && a.Attached && a.Status != "closed" && proto.ValidLocalID(a.ID) {
			id := a.ID
			if machine != "" {
				id = hosts.Tag(machine, id)
			}
			return id, nil
		}
	}

	if machine != "" {
		hm, err := r.manager()
		if err != nil {
			return "", err
		}
		if err = hm.AddProject(ctx, machine, spec.Project); err != nil {
			return "", err
		}
		id, err := hm.LaunchMove(ctx, machine, spec, "move-"+key)
		if err != nil {
			return "", err
		}
		return id, nil
	}
	if err := r.ws.Registry.AddProject(spec.Project, nil); err != nil {
		return "", err
	}
	receipt, err := r.o.engine.Dispatch(orch.NewCommand("move-open:"+key, orch.CmdSessionStart, "", orch.StartPayload{Owner: true, Key: "move", Spec: spec}))
	if err != nil {
		return "", err
	}
	result := r.ws.MoveOutcome(receipt)
	if f := result.Err; f != nil {
		return "", &proto.Error{Code: f.Code, Message: f.Message, Detail: f.Detail}
	}
	return result.AgentID, nil
}
func (r moveRuntime) Close(ctx context.Context, id string) error {
	if hosts.Tagged(id) {
		host, agent := hosts.Untag(id)
		hm, err := r.online(ctx, host)
		if err != nil {
			return err
		}
		_, err = hm.Operation(ctx, host, ops.Msg{Op: "session.move.close", Agent: agent})
		return err
	}
	a, err := r.ws.Agents.Get(id)
	if err != nil {
		return r.Checkpoint(ctx, id)
	}
	if err = r.ws.Registry.AgentWorktree(a.Summary().Cwd, false); err != nil {
		return err
	}
	if _, err = r.o.engine.DispatchWait(orch.NewCommand("move-close:"+id, orch.CmdSessionClose, id, nil), time.Minute); err != nil {
		return err
	}
	for {
		a, err := r.ws.Agents.Get(id)
		if err != nil || !a.Summary().Attached || a.Summary().Status == "closed" {
			return r.Checkpoint(ctx, id)
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(25 * time.Millisecond):
		}
	}
}
func (r moveRuntime) Deliver(ctx context.Context, id, key, text string) error {
	if hosts.Tagged(id) {
		host, agent := hosts.Untag(id)
		hm, err := r.online(ctx, host)
		if err != nil {
			return err
		}
		return hm.MovePrompt(ctx, host, agent, key, text)
	}

	_, err := r.o.engine.Dispatch(orch.NewCommand(key, orch.CmdMessageSend, id, orch.SendPayload{Text: text, Mode: "auto", Origin: orch.OriginUser}))
	return err
}
func (r moveRuntime) Untrack(ctx context.Context, id, tree string) error {
	h, err := r.Host(ctx, id)
	if err != nil {
		return err
	}
	dir, err := h.Call(ops.Msg{Op: "exec", Cwd: tree, Argv: []string{"git", "rev-parse", "--absolute-git-dir"}, TimeoutMs: 10000})
	if err != nil {
		return err
	}
	if dir.Code != 0 {
		return errors.New("Cannot find the old worktree")
	}
	marker := strings.TrimSpace(string(dir.Stdout)) + "/anywhere"
	if _, err = h.Call(ops.Msg{Op: "fs.remove", Path: marker}); err != nil && !os.IsNotExist(err) {
		check, e := h.Call(ops.Msg{Op: "fs.stat", Path: marker})
		if e != nil || check.Exists {
			return err
		}
	}
	if id != "" {
		hm, err := r.manager()
		if err != nil {
			return err
		}
		_, err = hm.Call(ctx, id, "ack", map[string]any{"type": "worktree.track", "path": tree, "tracked": false})
		return err
	}
	return r.ws.Registry.Track(tree, false)
}

func moveCommand(m *sessionmove.Manager, cmd orch.Command) (*orch.Receipt, error) {
	if cmd.Kind != orch.CmdMessageSend {
		return nil, nil
	}
	var p orch.SendPayload
	if err := json.Unmarshal(cmd.Payload, &p); err != nil {
		return nil, err
	}
	held, err := m.Hold(cmd.Session, cmd.ID, p.Text)
	if !held {
		return nil, err
	}
	return &orch.Receipt{Result: json.RawMessage(`{"queued":true}`)}, err
}

func (r moveRuntime) Guard(ctx context.Context, agent, request, mode string) ([]proto.MoveHeld, error) {
	if !hosts.Tagged(agent) {
		return nil, nil
	}
	host, id := hosts.Untag(agent)
	hm, err := r.online(ctx, host)
	if err != nil {
		return nil, err
	}
	reply, err := hm.Operation(ctx, host, ops.Msg{Op: "session.move.guard", Agent: id, Key: request, Cmd: mode})
	return reply.MoveHeld, err
}

func (r moveRuntime) Configure(ctx context.Context, id string, source proto.AgentSummary) error {
	if hosts.Tagged(id) {
		host, agent := hosts.Untag(id)
		hm, err := r.online(ctx, host)
		if err != nil {
			return err
		}
		_, err = hm.Operation(ctx, host, ops.Msg{Op: "session.move.metadata", Agent: agent, Text: source.Title, Pinned: source.Pinned})
		if err != nil {
			return err
		}
		return r.Checkpoint(ctx, id)
	}
	a, err := r.ws.Agents.Get(id)
	if err != nil {
		return err
	}
	a.Rename(source.Title)
	a.SetPinned(source.Pinned)
	return r.Checkpoint(ctx, id)
}

func (r moveRuntime) Checkpoint(ctx context.Context, agent string) error {
	if hosts.Tagged(agent) {
		host, _ := hosts.Untag(agent)
		hm, err := r.online(ctx, host)
		if err != nil {
			return err
		}
		_, err = hm.Operation(ctx, host, ops.Msg{Op: "session.move.checkpoint"})
		return err
	}
	r.o.sink.Flush()
	return r.checkpoint()
}
