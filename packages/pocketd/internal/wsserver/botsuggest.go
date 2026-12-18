package wsserver

import (
	"cmp"
	"slices"
	"strings"

	"pocketd/internal/automation"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// suggestions is what a review of the bot's work finds worth a next step, newest first: the last worker of each piece
// of work (a thread and title, so a retry takes over), the last run of each of its wakes and each open ticket it filed, when that failed. Only failures in projects
// (paths of the bot's Projects) count, a worker's by workerIn of its session; one that failed before its session
// started has none and touched nothing, so it counts. A paused bot, or one the owner hasn't
// let review, finds nothing.
func suggestions(in activityInput, projects []string, workerIn func(agent string) bool, dismissed map[string]bool) []proto.Suggestion {
	if !in.Bot.Reviews || in.Bot.Paused {
		return nil
	}
	var out []proto.Suggestion
	workers := slices.SortedStableFunc(slices.Values(in.Workers), func(a, b orch.Delegation) int { return cmp.Compare(b.CreatedAt, a.CreatedAt) })
	seen := map[[2]string]bool{}
	for _, t := range workers {
		work := [2]string{t.ParentID, t.Title}
		if seen[work] {
			continue
		}
		seen[work] = true
		if t.Status == orch.TaskFailed && (t.ChildID == "" || workerIn(t.ChildID)) {
			out = append(out, proto.Suggestion{ID: "worker:" + t.TaskID, At: cmp.Or(t.SettledAt, t.CreatedAt), Title: "Worker failed: " + automation.Plain(t.Title, 120),
				Why: automation.Plain(t.Error, 200), AgentID: t.ChildID, TaskID: t.TaskID})
		}
	}
	autos := map[string]proto.Automation{}
	for _, a := range in.Autos {
		if a.BotID == in.Bot.ID && inProjects(a.Folder, projects) {
			autos[a.ID] = a
		}
	}
	last := map[string]proto.Run{}
	for _, r := range in.Runs {
		if _, ok := autos[r.AutomationID]; ok && r.Status != "skipped" && r.StartedAt >= last[r.AutomationID].StartedAt {
			last[r.AutomationID] = r
		}
	}
	for id, r := range last {
		if r.Status == "failed" {
			out = append(out, proto.Suggestion{ID: "run:" + r.ID, At: cmp.Or(r.FinishedAt, r.StartedAt), Title: "Run failed: " + automation.Plain(autos[id].Name, 120),
				Why: automation.Plain(r.Why, 200), AgentID: r.AgentID})
		}
	}
	for _, t := range in.Tickets {
		if t.FiledBy == in.Bot.ID && t.State != proto.TicketClosed && t.Status == proto.TicketFailed && inProjects(t.Folder, projects) {
			out = append(out, proto.Suggestion{ID: "ticket:" + t.ID + "/" + t.AgentID, At: cmp.Or(t.ChangedAt, t.CreatedAt), Title: "Ticket failed: " + automation.Plain(t.Title, 120),
				Why: automation.Plain(t.Why, 200), AgentID: t.AgentID, TicketID: t.ID})
		}
	}
	out = slices.DeleteFunc(out, func(s proto.Suggestion) bool { return dismissed[s.ID] })
	slices.SortFunc(out, func(a, b proto.Suggestion) int { return cmp.Or(cmp.Compare(b.At, a.At), strings.Compare(a.ID, b.ID)) })
	return out
}

func inProjects(folder string, projects []string) bool {
	return folder != "" && slices.ContainsFunc(projects, func(p string) bool { return folder == p || strings.HasPrefix(folder, p+"/") })
}
