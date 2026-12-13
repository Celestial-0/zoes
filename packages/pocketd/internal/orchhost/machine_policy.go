package orchhost

import (
	"cmp"
	"context"
	"encoding/json"
	"strings"

	"pocketd/internal/hosts"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/timeline"
)

func (h *Host) AuthorizeAgent(ctx context.Context, caller string, cmd orch.Command) (string, error) {
	if err := h.CheckTaskFollowUp(cmd); err != nil {
		return "", err
	}
	var p struct {
		Environment string `json:"environmentId"`
		Title       string `json:"title"`
		Brief       string `json:"brief"`
		Prompt      string `json:"prompt"`
		Text        string `json:"text"`
		Isolation   string `json:"isolation"`
		Checkout    string `json:"checkout"`
		TaskID      string `json:"taskId"`
		Action      string `json:"action"`
		TargetID    string `json:"targetId"`
	}
	if err := json.Unmarshal(cmd.Payload, &p); err != nil && len(cmd.Payload) > 0 {
		return "", err
	}
	action := "run"
	target := cmd.Session
	switch cmd.Kind {
	case orch.CmdDelegate:
		if h.hasDirectTarget(p.Environment) {
			return "", nil
		}
		if h.Tasks != nil && (p.Environment == "" || p.Environment == "auto" || p.Environment == "this-mac" || h.Tasks.HasBridge() || h.Policy != nil && h.Policy.HasClient()) {
			return "", nil
		}
	case orch.CmdSessionCreate:
	case orch.CmdTransferMerge:
		if !hosts.Tagged(p.TargetID) {
			return "", nil
		}
		p.Environment, _ = hosts.Untag(p.TargetID)
		target = p.TargetID
	case orch.CmdDelegateCancel:
		tree, err := h.engine.Store().TaskTree(p.TaskID)
		if err != nil {
			return "", err
		}
		for _, task := range tree {
			if h.hasDirectTarget(task.Environment) && task.ChildID == "" {
				continue
			}
			if task.Terminal() || task.Environment == "" || task.ChildID == "" && (task.Environment == "auto" || h.Tasks != nil && h.Tasks.HasBridge()) {
				continue
			}
			if _, err := h.AuthorizeMachine(ctx, caller, task.Environment, "remove", task.Title, false); err != nil {
				return "", err
			}
		}
		return "", nil
	case orch.CmdMessageSend, orch.CmdTurnInterrupt, orch.CmdTurnSendNow, orch.CmdSessionStop, orch.CmdSessionClose, orch.CmdSessionOrganize, orch.CmdSessionRename, orch.CmdSessionRetitle, orch.CmdSessionConfig, orch.CmdQueueEdit, orch.CmdQueueCancel, orch.CmdQueueReorder, orch.CmdQueueSendNow, orch.CmdRequestAnswer, orch.CmdWorkflowStop:
		if !hosts.Tagged(cmd.Session) {
			return "", nil
		}
		p.Environment, _ = hosts.Untag(cmd.Session)
		if cmd.Kind == orch.CmdSessionClose || p.Action == "archive" {
			action = "remove"
		}
	default:
		return "", nil
	}
	if p.Environment == "" {
		return "", nil
	}
	title := cmp.Or(p.Title, p.Brief, p.Prompt, p.Text)
	if title == "" {
		if s, ok := h.Summary(target); ok {
			title = s.Title
		}
	}
	ownTree := p.Isolation == "worktree" || p.Isolation == "" && cmd.Kind == orch.CmdDelegate || p.Checkout == "worktree"
	access, err := h.AuthorizeMachine(ctx, caller, p.Environment, action, title, ownTree)
	if err != nil {
		return "", err
	}
	if hosts.Tagged(target) {
		if summary, ok := h.Summary(target); ok && orch.Broader(summary.Access, access) {
			return "", &orch.Failure{Code: orch.CodeForbidden, Message: "That task exceeds the machine's highest access"}
		}
	}
	return access, nil
}

func (h *Host) AuthorizeMachine(ctx context.Context, caller, id, action, title string, worktree bool) (string, error) {
	if h.Policy == nil {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "Machine policy isn't available"}
	}
	key := id + ":" + action
	if access, ok := orch.Approved(ctx, key); ok {
		return access, nil
	}
	a, err := h.agent(caller)
	if err != nil {
		return "", err
	}
	summary := a.Summary()
	name := ""
	if h.Hosts != nil {
		for _, host := range h.Hosts.List() {
			if host.ID == id || action == "link" && host.Name == id {
				id = host.ID
				name = host.Name
			}
		}
	}
	if name == "" && action != "link" {
		return "", &orch.Failure{Code: orch.CodeNotFound, Message: "That machine isn't linked"}
	}
	if action == "link" && name == "" {
		name = "a machine"
	}
	projectID, projectName := "", summary.Project
	if path, ok := projectPath(h.Projects.Load(), summary.Project, summary.Cwd); ok {
		projectID = h.Projects.Load().Repos[path].ID
		projectName = h.Projects.Load().Name(path)
	}
	title = strings.TrimSpace(title)
	access, err := h.Policy.Authorize(ctx, proto.MachineRequest{MachineID: id, MachineName: name, Action: action, Title: title, ProjectID: projectID, ProjectName: projectName, Access: summary.Access, Worktree: worktree}, caller)
	if err == nil {
		orch.RememberApproval(ctx, key, access)
	}
	return access, err
}

func (h *Host) remoteAccess(id, caller, access string) (string, error) {
	if h.Policy == nil {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "Machine policy isn't available"}
	}
	p, err := h.Policy.Get(id)
	if err != nil {
		return "", err
	}
	if p.AgentsFromOthers == "nothing" {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "That machine isn't available to agents"}
	}
	if parent, ok := h.Summary(caller); ok {
		access = machinepolicy.Ceiling(access, parent.Access)
	}
	return machinepolicy.Ceiling(p.HighestAccess, access), nil
}

func (h *Host) MachineGranted(caller string, r proto.MachineRequest) {
	a, err := h.agent(caller)
	if err != nil {
		return
	}
	name := a.Provider()
	if p := providers.Get(name); p != nil {
		name = p.Name
	}
	if a.Provider() == "claude" {
		name = "Claude"
	}
	a.Record(timeline.Event{Kind: "notice", Origin: "machine-grant:" + r.MachineID, Text: name + " can use " + r.MachineName + " for " + r.ProjectName})
}

func (h *Host) VisibleSession(id string) bool {
	if !hosts.Tagged(id) {
		return true
	}
	if h.Policy == nil {
		return false
	}
	machine, _ := hosts.Untag(id)
	p, err := h.Policy.Get(machine)
	return err == nil && p.AgentsFromOthers != "nothing"
}

func (h *Host) MoveSession(ctx context.Context, caller, session, machine, request string, now bool) error {
	if h.Policy == nil || h.Moves == nil {
		return &orch.Failure{Code: orch.CodeForbidden, Message: "Session moves aren't available"}
	}
	source, ok := h.Summary(session)
	if !ok {
		return &orch.Failure{Code: orch.CodeNotFound, Message: "That session isn't running"}
	}
	parent, ok := h.Summary(caller)
	if !ok {
		return &orch.Failure{Code: orch.CodeNotFound, Message: "The caller isn't running"}
	}
	name := "this Mac"
	if machine != "" {
		name = ""
		if h.Hosts != nil {
			for _, host := range h.Hosts.List() {
				if host.ID == machine {
					name = host.Name
				}
			}
		}
		if name == "" {
			return &orch.Failure{Code: orch.CodeNotFound, Message: "That machine isn't linked"}
		}
	}
	access, who, err := h.Policy.AuthorizeBy(ctx, proto.MachineRequest{MachineID: machine, MachineName: name, Action: "move", Title: source.Title, ProjectID: source.ProjectID, ProjectName: source.Project, Access: parent.Access, Worktree: true}, caller)
	if err != nil {
		return err
	}
	return h.Moves.Start(ctx, request, session, machine, "agent:"+caller, who, now, access)
}
