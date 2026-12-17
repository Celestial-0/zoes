package mcp

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"pocketd/internal/machine"
	"slices"
	"strings"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

// contextBudget bounds the conversation a fork or merge_back carries.
const contextBudget = 24_000

// ContextBlock is a conversation as plain text for another agent: newest
// first until the budget, then put back in order, tool calls as one line.
func ContextBlock(title string, items []proto.Item, after int64) string {
	var lines []string
	used := 0
	for i := len(items) - 1; i >= 0; i-- {
		it := items[i]
		if it.ParentToolUseID != "" || it.Seq <= after {
			continue
		}
		var line string
		switch it.Kind {
		case "user":
			line = "User: " + clip(it.Text, 4000)
		case "assistant":
			line = "Assistant: " + clip(it.Text, 4000)
		case "tool":
			if it.Call != nil {
				d := it.Call.Detail
				line = "Tool " + it.Call.Name + ": " + clip(strings.TrimSpace(d.Command+" "+d.Path+" "+d.Query), 200)
			}
		}
		if line == "" {
			continue
		}
		if used+len(line) > contextBudget {
			lines = append(lines, "[earlier conversation left out]")
			break
		}
		used += len(line)
		lines = append(lines, line)
	}
	slices.Reverse(lines)
	return fmt.Sprintf("<context source=%q>\n%s\n</context>", title, strings.Join(lines, "\n\n"))
}

func groupB() []Tool {
	return []Tool{
		{Name: "zoes_thread_move", Group: "B", Description: "Move a session and its code to a linked machine. Waits for its turn and tasks by default. Machine policy applies.", Schema: `{"type":"object","required":["machineId","requestId"],"properties":{"threadId":{"type":"string"},"machineId":{"type":"string"},"requestId":{"type":"string"},"now":{"type":"boolean"}}}`, Run: threadMove},
		{Name: "zoes_thread_transfer", Group: "B",
			Description: "Move conversation context between sessions. 'fork' copies a session into a new one, on any agent; 'merge_back' sends a summary of this session since the split into a related session; 'status' lists transfers. Never touches git.",
			Schema: `{"type":"object","required":["action"],"properties":{"action":{"type":"string","enum":["fork","merge_back","status"]},"threadId":{"type":"string"},"targetThreadId":{"type":"string"},"target":` + targetSchema +
				`,"isolation":{"type":"string","enum":["shared","worktree"]},"title":{"type":"string"},"prompt":{"type":"string"},"sourcePoint":{"type":"integer"}}}`,
			Run: threadTransfer},
		{Name: "zoes_thread_update", Group: "B",
			Description: "Rename a session, or have Zoes name it again from its latest prompts and reply.",
			Schema:      `{"type":"object","properties":{"threadId":{"type":"string"},"title":{"type":"string"},"regenerateTitle":{"type":"boolean"},"clientRequestId":{"type":"string"}}}`,
			Run:         threadUpdate},
		{Name: "schedule_task", Group: "B",
			Description: "Create or update a schedule: an Automation that runs a prompt on a schedule or a local webhook. Bound to a session, it posts there. enabled false pauses it. " +
				"From a bot, it runs as that bot (or as bot, any bot on the host) and is saved paused until the user turns it on; a bot changes only the schedules it made.",
			Schema: `{"type":"object","required":["prompt"],"properties":{"id":{"type":"string"},"name":{"type":"string"},"prompt":{"type":"string"},"agent":{"type":"string"},"schedule":{"type":"object","required":["kind"],"properties":{"kind":{"type":"string","enum":["days","interval"]},"days":{"type":"array","items":{"type":"integer","minimum":0,"maximum":6},"description":"days only: 0 is Sunday, 6 is Saturday."},"time":{"type":"string","description":"days only: HH:MM, 24-hour, in timeZone, else this Mac's local time."},"everyMin":{"type":"integer","minimum":5,"maximum":10080,"description":"interval only: minutes between runs."}},"description":"days: on the listed days of the week at time. interval: every everyMin minutes. Leave it out only with webhook true."},` +
				`"timeZone":{"type":"string","description":"days only: the IANA zone time is in, such as Asia/Ho_Chi_Minh; omitted keeps the one it has, else this Mac's."},"bindToThisSession":{"type":"boolean"},"webhook":{"type":"boolean"},"webhookSecret":{"type":"string"},"enabled":{"type":"boolean"},` +
				`"bot":{"type":"string","description":"Bots only: the name of any bot on this host (list_bots names them), to run the schedule as; omitted runs it as you."}}}`,
			Run: scheduleTask},
		{Name: "list_scheduled_tasks", Group: "B",
			Description: "List schedules (Automations), with who made each.",
			Schema:      `{"type":"object","properties":{"mine":{"type":"boolean"}}}`,
			Run:         listSchedules},
		{Name: "delete_scheduled_task", Group: "B",
			Description: "Delete a schedule.",
			Schema:      `{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}`,
			Run:         deleteSchedule},
		{Name: "run_scheduled_task_now", Group: "B",
			Description: "Run a schedule now; returns once its run has started.",
			Schema:      `{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}`,
			Run:         runScheduleNow},
		{Name: "zoes_environment_links", Group: "B",
			Description: "List machines available to agents. Machines set to Nothing are hidden. Ask me first pauses remote actions for a user card; tasks cannot exceed machine or caller access.",
			Schema:      `{"type":"object","properties":{}}`,
			Run:         environmentLinks},
		{Name: "zoes_environment_link", Group: "B",
			Description: "Ask the user to add a machine. Adding a machine always requires a user card.",
			Schema: `{"type":"object","properties":{"environmentId":{"type":"string","description":"The host's id or name."},"hint":{"type":"string","description":"The address or ~/.ssh/config name to fill in."},` +
				`"reason":{"type":"string","description":"Why this session needs it, shown on the card."}}}`,
			Run: environmentLink},
		{Name: "zoes_environment_unlink", Group: "B",
			Description: "Ask the user to unlink a machine. Unlinking always requires a user card and is refused while tasks run there.",
			Schema:      `{"type":"object","required":["environmentId"],"properties":{"environmentId":{"type":"string"}}}`,
			Run:         environmentUnlink},
	}
}

func environments(c *Call) (Environments, error) {
	envs := c.Host.Environments()
	if envs == nil {
		return nil, fail(orch.CodeUnavailable, "Linked hosts are off")
	}
	return envs, nil
}

func environmentLinks(ctx context.Context, c *Call) (any, error) {
	envs, err := environments(c)
	if err != nil {
		return nil, err
	}
	links := []map[string]any{}
	for _, e := range envs.List() {
		link := map[string]any{"environmentId": e.ID, "label": e.Label, "status": "unreachable"}
		if e.State == "online" {
			link["status"] = "reachable"
		}
		if e.Error != "" {
			link["lastError"] = e.Error
		}
		links = append(links, link)
	}
	return map[string]any{"links": links, "notListed": "Only machines available to agents are listed. zoes_environment_link asks the user to link a machine."}, nil
}

func environmentLink(ctx context.Context, c *Call) (any, error) {
	var p proto.HostLink
	if err := c.args(&p); err != nil {
		return nil, err
	}
	envs, err := environments(c)
	if err != nil {
		return nil, err
	}
	gate, ok := c.Host.(interface {
		AuthorizeMachine(context.Context, string, string, string, string, bool) (string, error)
	})
	if !ok {
		return nil, fail(orch.CodeForbidden, "Machine permission cards aren't available")
	}
	if _, err := gate.AuthorizeMachine(ctx, c.Caller.ID, cmp.Or(p.EnvironmentID, p.Hint), "link", p.Reason, false); err != nil {
		return nil, err
	}
	if err := envs.Card(c.Caller.ID, p); err != nil {
		return nil, err
	}
	return map[string]any{"status": "pending"}, nil
}

func environmentUnlink(ctx context.Context, c *Call) (any, error) {
	var p struct {
		EnvironmentID string `json:"environmentId"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	// The user linked the host, so a bot never asks to unlink it, even through a card.
	if isBot(c) {
		return nil, fail(orch.CodeForbidden, "A bot cannot unlink a host: the user linked it, so only the user's own sessions unlink it. Ask the user in your reply instead")
	}
	envs, err := environments(c)
	if err != nil {
		return nil, err
	}
	running, err := c.Host.Engine().Store().Delegations(`environment_id = ? AND status IN ('queued', 'starting', 'working')`, p.EnvironmentID)
	if err != nil {
		return nil, err
	}
	if len(running) > 0 {
		return nil, fail(orch.CodeConflict, fmt.Sprintf("%d task(s) run on %s; cancel them before unlinking it", len(running), p.EnvironmentID))
	}
	gate, ok := c.Host.(interface {
		AuthorizeMachine(context.Context, string, string, string, string, bool) (string, error)
	})
	if !ok {
		return nil, fail(orch.CodeForbidden, "Machine permission cards aren't available")
	}
	if _, err := gate.AuthorizeMachine(ctx, c.Caller.ID, p.EnvironmentID, "unlink", "", false); err != nil {
		return nil, err
	}
	running, err = c.Host.Engine().Store().Delegations(`environment_id = ? AND status IN ('queued', 'starting', 'working')`, p.EnvironmentID)
	if err != nil {
		return nil, err
	}
	if len(running) > 0 {
		return nil, fail(orch.CodeConflict, "Tasks are running on that machine")
	}
	if err := envs.Remove(p.EnvironmentID); err != nil {
		return nil, err
	}
	return map[string]any{"environmentId": p.EnvironmentID, "removed": true}, nil
}

func threadTransfer(ctx context.Context, c *Call) (any, error) {
	var p struct {
		Action      string `json:"action"`
		ThreadID    string `json:"threadId"`
		TargetID    string `json:"targetThreadId"`
		Target      target `json:"target"`
		Isolation   string `json:"isolation"`
		Title       string `json:"title"`
		Prompt      string `json:"prompt"`
		SourcePoint int64  `json:"sourcePoint"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	if p.Target.Environment != "" {
		return nil, fail(orch.CodeUnsupported, "A transfer runs on this "+machine.Word+"; it can't go to a linked host")
	}
	src, _, err := session(c, p.ThreadID)
	if err != nil {
		return nil, err
	}
	e := c.Host.Engine()
	switch p.Action {
	case "status":
		ts, err := e.Store().Transfers(src.ID)
		if err != nil {
			return nil, err
		}
		if ts == nil {
			ts = []orch.Transfer{}
		}
		return map[string]any{"threadId": src.ID, "link": Link(src.ID), "transfers": ts}, nil
	case "fork":
		if err := noLaunch(c); err != nil {
			return nil, err
		}
		if err := ceiling(c, src); err != nil {
			return nil, err
		}
		items := c.Host.Items(src.ID)
		if p.SourcePoint > 0 {
			items = slices.DeleteFunc(slices.Clone(items), func(it proto.Item) bool { return it.Seq > p.SourcePoint })
		}
		agent := cmp.Or(p.Target.Agent, src.Provider)
		native := agent == src.Provider && p.SourcePoint == 0 && (agent == "claude" || agent == "codex")
		r, err := c.dispatch(orch.NewCommand("", orch.CmdTransferFork, src.ID, orch.TransferPayload{Agent: agent, Model: p.Target.Model, Isolation: p.Isolation, Title: p.Title,
			Prompt: p.Prompt, SourcePoint: p.SourcePoint, Context: ContextBlock(src.Title, items, 0), Native: native}))
		if err != nil {
			return nil, err
		}
		id, status := launched(c, r, time.Now().Add(MaxWait))
		out := map[string]any{"status": status, "sourceThreadId": src.ID, "native": native}
		if id != "" {
			out["threadId"], out["link"] = id, Link(id)
		}
		return out, nil
	case "merge_back":
		if p.TargetID == "" {
			return nil, fail(orch.CodeInvalid, "merge_back needs targetThreadId")
		}
		dst, row, err := session(c, p.TargetID)
		if err != nil {
			return nil, err
		}
		if err := ceiling(c, dst); err != nil {
			return nil, err
		}
		forks, _ := e.Store().Transfers(src.ID)
		items := sinceSplit(c.Host.Items(src.ID), forks, src.ID, dst.ID, row)
		block := ContextBlock(src.Title, items, 0)
		text := "Context merged back from session " + src.ID + " (" + src.Title + "), since it split from this one:\n\n" + block
		r, err := c.dispatch(orch.NewCommand("", orch.CmdTransferMerge, src.ID, orch.TransferPayload{TargetID: dst.ID, Context: text}))
		if err != nil {
			return nil, err
		}
		return map[string]any{"result": r.Result, "targetThreadId": dst.ID, "link": Link(dst.ID)}, nil
	}
	return nil, fail(orch.CodeInvalid, "action is fork, merge_back or status")
}

// sinceSplit is what src said after it and dst split: from the fork between
// them, which leaves out the history a fork inherits, else from when dst was
// made under src.
func sinceSplit(items []proto.Item, forks []orch.Transfer, src, dst string, dstRow *orch.Session) []proto.Item {
	var cut int64
	if dstRow != nil && dstRow.ParentID == src {
		cut = dstRow.CreatedAt
	}
	for _, t := range forks {
		if t.Kind == "fork" && (t.Source == src && t.Target == dst || t.Source == dst && t.Target == src) {
			cut = t.CreatedAt
		}
	}
	return slices.DeleteFunc(slices.Clone(items), func(it proto.Item) bool { return it.Ts < cut })
}

func threadUpdate(ctx context.Context, c *Call) (any, error) {
	var p struct {
		ThreadID        string `json:"threadId"`
		Title           string `json:"title"`
		Regenerate      bool   `json:"regenerateTitle"`
		ClientRequestID string `json:"clientRequestId"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	sum, _, err := session(c, p.ThreadID)
	if err != nil {
		return nil, err
	}
	if err := ceiling(c, sum); err != nil {
		return nil, err
	}
	e := c.Host.Engine()
	switch {
	case p.Regenerate:
		r, err := c.dispatch(orch.NewCommand(commandID(c, "zoes_thread_update", p.ClientRequestID), orch.CmdSessionRetitle, sum.ID, nil))
		if err != nil {
			return nil, err
		}
		e.Wait(r.Effects, 30*time.Second)
	case strings.TrimSpace(p.Title) != "":
		if _, err := c.dispatchWait(orch.NewCommand(commandID(c, "zoes_thread_update", p.ClientRequestID), orch.CmdSessionRename, sum.ID, orch.TitlePayload{Title: p.Title}), 10*time.Second); err != nil {
			return nil, err
		}
	default:
		return nil, fail(orch.CodeInvalid, "Give title or regenerateTitle")
	}
	now, _ := c.Host.Summary(sum.ID)
	return map[string]any{"threadId": sum.ID, "title": now.Title, "link": Link(sum.ID)}, nil
}

func schedules(c *Call) (Schedules, error) {
	s := c.Host.Schedules()
	if s == nil {
		return nil, fail(orch.CodeUnavailable, "Automations are off")
	}
	return s, nil
}

// schedule is the Automation id names, if the caller may change it: one
// running with no broader access than the caller's own.
func schedule(c *Call, s Schedules, id string) (proto.Automation, error) {
	a, ok := s.Get(id)
	if !ok {
		return a, fail(orch.CodeNotFound, "Unknown schedule "+id)
	}
	if orch.Broader(a.Access, c.Caller.Access) {
		return a, fail(orch.CodeForbidden, "That schedule runs with broader access than this session")
	}
	return a, nil
}

// scheduleBot is who a schedule call acts for: caller, the bot the calling session runs as ("" for a session that
// is no bot), and as, the bot a schedule it makes runs as: the caller, or name, any bot on the host. A session
// shown as a bot whose run can't be found is refused, never taken for a plain one.
func scheduleBot(c *Call, name string) (caller, as string, err error) {
	var hop orch.Hop
	if e := c.Host.Engine(); e != nil && e.Bots != nil {
		hop = e.Bots(c.Caller.ID, name)
	}
	switch {
	case hop.Caller == nil && c.Caller.Bot != nil, hop.Caller != nil && hop.Caller.BotID == "":
		return "", "", fail(orch.CodeForbidden, "This bot's run can't be found, so it can't change schedules")
	case hop.Caller == nil && name != "":
		return "", "", fail(orch.CodeInvalid, "Only a bot names a bot to run a schedule as")
	case hop.Caller == nil:
		return "", "", nil
	case name == "":
		return hop.Caller.BotID, hop.Caller.BotID, nil
	case hop.Target == "":
		return "", "", fail(proto.CodeUnknownBot, "No bot on this host is named "+name+"; list_bots names them")
	}
	// A hand-off refusal doesn't apply: a schedule's run starts on its own, when it is due.
	return hop.Caller.BotID, hop.Target, nil
}

func scheduleTask(ctx context.Context, c *Call) (any, error) {
	var p struct {
		ID            string          `json:"id"`
		Name          string          `json:"name"`
		Prompt        string          `json:"prompt"`
		Agent         string          `json:"agent"`
		Schedule      *proto.Schedule `json:"schedule"`
		TimeZone      string          `json:"timeZone"`
		Bind          bool            `json:"bindToThisSession"`
		Webhook       bool            `json:"webhook"`
		WebhookSecret string          `json:"webhookSecret"`
		Enabled       *bool           `json:"enabled"`
		Bot           string          `json:"bot"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, err := schedules(c)
	if err != nil {
		return nil, err
	}
	caller, as, err := scheduleBot(c, p.Bot)
	if err != nil {
		return nil, err
	}
	if caller != "" && p.Bind {
		return nil, fail(orch.CodeForbidden, "A bot's schedule starts a new run of the bot; it can't post into this session")
	}
	a := proto.Automation{Enabled: true, Access: c.Caller.Access, CreatedBy: c.Caller.ID}
	wasOn := false
	if p.ID != "" {
		if a, err = schedule(c, s, p.ID); err != nil {
			return nil, err
		}
		if caller != "" && a.CreatedByBot != caller {
			return nil, fail(orch.CodeForbidden, "A bot changes only the schedules it made")
		}
		wasOn = a.Enabled
	}
	if caller != "" && (p.ID == "" || p.Bot != "") {
		a.BotID, a.CreatedByBot = as, caller
	}
	a.Name = cmp.Or(p.Name, cmp.Or(a.Name, clip(firstLine(p.Prompt), 60)))
	a.Prompt = cmp.Or(p.Prompt, a.Prompt)
	a.Provider = cmp.Or(p.Agent, cmp.Or(a.Provider, c.Caller.Provider))
	a.Folder = cmp.Or(a.Folder, cmp.Or(c.Caller.Tree, c.Caller.Cwd))
	kinds := c.Host.Agents()
	i := slices.IndexFunc(kinds, func(k AgentKind) bool { return k.ID == a.Provider })
	if i < 0 {
		return nil, fail(orch.CodeInvalid, "Unknown agent "+a.Provider)
	}
	access, _, err := orch.Access(cmp.Or(a.Access, c.Caller.Access), orch.AgentInfo{Known: true, Access: kinds[i].Access, NeverAsks: kinds[i].NeverAsks})
	if err != nil {
		return nil, err
	}
	// Empty stays empty: the run goes on the agent's own settings.
	if a.Access != "" {
		a.Access = access
	}
	if p.Schedule != nil {
		a.Schedule = *p.Schedule
	}
	if p.TimeZone != "" {
		a.TimeZone = p.TimeZone
	}
	if p.Bind {
		a.Bound = c.Caller.ID
	}
	if p.Webhook {
		a.Webhook = true
		a.WebhookSecret = p.WebhookSecret
		if a.Schedule.Kind == "" {
			a.Schedule = proto.Schedule{Kind: "webhook"}
		}
	}
	// Only days have a clock: the zone an earlier days schedule had goes with it, but one asked for beside an interval is refused.
	if p.TimeZone == "" && a.Schedule.Kind != "days" {
		a.TimeZone = ""
	}
	if p.Enabled != nil {
		a.Enabled = *p.Enabled
	}
	switch {
	case caller != "":
		// A bot never turns a schedule on: the user does, from a client, and a bot's edit pauses it until then.
		a.Enabled = false
	case a.BotID != "" && !wasOn:
		// Nor does any session turn on a schedule that runs as a bot.
		a.Enabled = false
	case a.Enabled && (!wasOn || p.Enabled != nil && a.BotID == ""):
		// A session's own schedule is turned on for the person whose session it is: the owner, today.
		a.EnabledBy, a.EnabledAt = botstore.Owner, time.Now().UnixMilli()
	}
	saved, err := s.Save(a)
	if errors.Is(err, registry.ErrUnknownProject) {
		return nil, fail(proto.CodeUnknownProject, err.Error())
	}
	if err != nil {
		return nil, err
	}
	return saved, nil
}

// HookBase is the webhook address prefix; serve sets it once the listener is up.
var HookBase string

// WebhookURL is the address that runs a; only the owner's clients get it, never a session, whose transcript
// another session can read.
func WebhookURL(a proto.Automation) string {
	if !a.Webhook || a.WebhookToken == "" || HookBase == "" {
		return ""
	}
	return HookBase + "/hooks/" + a.ID + "/" + a.WebhookToken
}

func firstLine(s string) string {
	line, _, _ := strings.Cut(strings.TrimSpace(s), "\n")
	return line
}

func listSchedules(ctx context.Context, c *Call) (any, error) {
	var p struct {
		Mine bool `json:"mine"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, err := schedules(c)
	if err != nil {
		return nil, err
	}
	out := []proto.Automation{}
	for _, a := range s.List() {
		if p.Mine && a.CreatedBy != c.Caller.ID {
			continue
		}
		out = append(out, a)
	}
	return map[string]any{"schedules": out}, nil
}

func deleteSchedule(ctx context.Context, c *Call) (any, error) {
	var p struct {
		ID string `json:"id"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, err := schedules(c)
	if err != nil {
		return nil, err
	}
	caller, _, err := scheduleBot(c, "")
	if err != nil {
		return nil, err
	}
	a, err := schedule(c, s, p.ID)
	if err != nil {
		return nil, err
	}
	if caller != "" && a.CreatedByBot != caller {
		return nil, fail(orch.CodeForbidden, "A bot deletes only the schedules it made")
	}
	if err := s.Delete(p.ID); err != nil {
		return nil, fail(orch.CodeNotFound, err.Error())
	}
	return map[string]any{"id": p.ID, "deleted": true}, nil
}

func runScheduleNow(ctx context.Context, c *Call) (any, error) {
	var p struct {
		ID string `json:"id"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, err := schedules(c)
	if err != nil {
		return nil, err
	}
	caller, _, err := scheduleBot(c, "")
	if err != nil {
		return nil, err
	}
	if caller != "" {
		return nil, fail(orch.CodeForbidden, "A bot doesn't run a schedule now; its schedules run once the user turns them on")
	}
	a, err := schedule(c, s, p.ID)
	if err != nil {
		return nil, err
	}
	if a.BotID != "" && !a.Enabled {
		return nil, fail(orch.CodeForbidden, "This schedule runs as a bot and the user hasn't turned it on")
	}
	run, err := s.RunNow(p.ID)
	if err != nil {
		return nil, fail(orch.CodeConflict, err.Error())
	}
	return run, nil
}

func threadMove(ctx context.Context, c *Call) (any, error) {
	var p struct {
		ThreadID  string `json:"threadId"`
		MachineID string `json:"machineId"`
		RequestID string `json:"requestId"`
		Now       bool   `json:"now"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	sum, _, err := session(c, p.ThreadID)
	if err != nil {
		return nil, err
	}
	if err = ceiling(c, sum); err != nil {
		return nil, err
	}
	mover, ok := c.Host.(interface {
		MoveSession(context.Context, string, string, string, string, bool) error
	})
	if !ok {
		return nil, fail(orch.CodeUnsupported, "Session moves aren't available")
	}
	if err = mover.MoveSession(ctx, c.Caller.ID, sum.ID, p.MachineID, p.RequestID, p.Now); err != nil {
		return nil, err
	}
	return map[string]any{"requestId": p.RequestID, "moving": true}, nil
}
