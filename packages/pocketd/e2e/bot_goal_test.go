package e2e

import (
	"encoding/json"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// toolReply has the bot's chat call a Zoes tool and gives what the tool answered.
func toolReply(p *Phone, home, call string) string {
	p.t.Helper()
	p.Prompt(home, "mcp "+call)
	var text string
	p.WaitFor(call, func(m Message) bool {
		if m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "assistant" {
			text = m.Item.Text
		}
		return text != ""
	})
	p.WaitFor("the turn's end", turnEnd(home))
	return strings.TrimPrefix(text, "echo: ")
}

// A bot opens a goal, runs a worker on it, can't call it done while its criterion is unchecked and sends the failure back
// to the worker once; a restart keeps the goal and its attempt, and the owner closes it.
func TestABotFollowsOneGoalThroughAWorkerARetryAndARestart(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	var opened struct{ GoalID string }
	reply := toolReply(phone, home, `goal_open {"text":"Fix keyboard focus","retries":1,"criteria":[{"text":"Focus reaches the last row","verify":true}]}`)
	json.Unmarshal([]byte(reply), &opened)
	goal := opened.GoalID
	if goal == "" {
		t.Fatalf("no goal opened: %s", reply)
	}
	commitFile(t, h.Repo, "api/a.go", "package api\n")
	phone.Prompt(home, `mcp delegate_task {"task":"put-file api/a.go x","title":"Fix","project":"`+h.Repo+`","goal":"`+goal+`"}`)
	store := storeOf(h)
	// Polling the phone would drop turn ends, so the store says when the bot has heard and gone idle; then the phone reads
	// past both turns, the delegating one and the wake.
	h.eventually("the worker done and the bot idle again", func() bool {
		ts, _ := store.Delegations(`goal_id = ?`, goal)
		s, _ := store.Session(home)
		q, _ := store.Queue(home, true)
		return len(ts) == 1 && ts[0].Status == "completed" && ts[0].Delivery == "delivered" &&
			s != nil && !s.Busy() && len(q) == 0
	})
	phone.WaitFor("the delegating turn's end", turnEnd(home))
	phone.WaitFor("the wake turn's end", turnEnd(home))
	fix := workOf(phone, home, "Fix")
	if fix.Goal == nil || fix.Goal.ID != goal || fix.Goal.Criteria[0].Status != "unchecked" {
		t.Fatalf("the worker's goal: %+v", fix.Goal)
	}
	if got := toolReply(phone, home, `goal_update {"goalId":"`+goal+`","state":"done"}`); !strings.Contains(got, "don't hold yet") {
		t.Fatalf("done with its criterion unchecked: %s", got)
	}
	toolReply(phone, home, `goal_check {"goalId":"`+goal+`","criterion":"c1","taskId":"`+fix.TaskID+`","check":{"status":"failed","how":"Tab through the table","evidence":"focus skips the last row","revision":"abc123"}}`)
	h.eventually("the failed check on the card", func() bool {
		g := workOf(phone, home, "Fix").Goal
		return g != nil && g.Criteria[0].Status == "failed"
	})
	toolReply(phone, home, `goal_retry {"goalId":"`+goal+`","taskId":"`+fix.TaskID+`","criterion":"c1"}`)
	attempt := func() []string {
		ts, _ := store.Delegations(`goal_id = ? ORDER BY created_at`, goal)
		var briefs []string
		for _, t := range ts[1:] {
			briefs = append(briefs, t.Brief)
		}
		return briefs
	}
	h.eventually("the corrective attempt at the same worker", func() bool {
		b := attempt()
		return len(b) == 1 && strings.Contains(b[0], "Corrective attempt 1 of 1") && strings.Contains(b[0], "focus skips the last row")
	})

	h.Restart()
	phone = h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	if g := workOf(phone, home, "Fix").Goal; g == nil || g.Attempts != 1 || g.Criteria[0].Status != "failed" || g.State != "open" {
		t.Fatalf("the goal after a restart: %+v", g)
	}
	if b := attempt(); len(b) != 1 {
		t.Fatalf("attempts after the restart: %q", b)
	}
	answerTo[Message](phone, "close", map[string]any{"type": "bot.goal.close", "botId": bot, "goalId": goal})
	h.eventually("the goal closed on the card", func() bool {
		g := workOf(phone, home, "Fix").Goal
		return g != nil && g.State == "closed"
	})
}
