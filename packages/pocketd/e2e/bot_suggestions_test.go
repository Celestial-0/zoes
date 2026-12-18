//go:build unix

package e2e

import (
	"encoding/json"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func botActivity(p *Phone, bot, id string) proto.BotActivity {
	p.Send(map[string]any{"type": "bot.activity", "id": id, "botId": bot})
	var out proto.BotActivity
	_ = json.Unmarshal([]byte(p.WaitFor("the activity "+id, func(m Message) bool {
		return m.Type == "bot.activity" && strings.Contains(m.Raw, `"id":"`+id+`"`)
	}).Raw), &out)
	return out
}

// With no account connected, a worker that failed becomes a suggestion once the owner lets the bot review, linking to
// the worker and saying why it failed; a dismissed one stays out.
func TestAFailedWorkerBecomesASuggestionOnceTheOwnerLetsTheBotReview(t *testing.T) {
	h := Start(t, launchReady(""), func(h *Harness) { h.resume = true })
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp delegate_task {"task":"hang","title":"Check the build","project":"`+h.Repo+`"}`)
	h.eventually("the worker at work", func() bool {
		ts := delegationsOf(phone, home)
		return len(ts) == 1 && ts[0].Status == "working"
	})
	h.Restart()

	phone = h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	task := settledAndWoken(h, phone, home, "failed")
	if got := botActivity(phone, bot, "off"); len(got.Suggestions) != 0 {
		t.Fatalf("suggestions before reviews are on: %+v", got.Suggestions)
	}

	phone.Send(map[string]any{"type": "bot.update", "id": "on", "botId": bot, "patch": map[string]any{"reviews": true}})
	phone.WaitFor("the update's ack", func(m Message) bool { return m.Type == "ack" && m.ID == "on" })
	got := botActivity(phone, bot, "review")
	if len(got.Suggestions) != 1 {
		t.Fatalf("suggestions = %+v", got.Suggestions)
	}
	s := got.Suggestions[0]
	t.Logf("suggestion: %+v", s)
	if s.ID != "worker:"+task.TaskID || s.TaskID != task.TaskID || s.Title != "Worker failed: Check the build" || !strings.Contains(s.Why, "restarted") {
		t.Fatalf("suggestion = %+v, task = %+v", s, task)
	}
	if again := botActivity(phone, bot, "again"); len(again.Suggestions) != 1 || again.Suggestions[0] != s {
		t.Fatalf("a second review = %+v", again.Suggestions)
	}

	phone.Send(map[string]any{"type": "bot.suggestion.dismiss", "id": "dis", "botId": bot, "suggestionId": s.ID})
	phone.WaitFor("the dismissal's ack", func(m Message) bool { return m.Type == "ack" && m.ID == "dis" })
	if after := botActivity(phone, bot, "after"); len(after.Suggestions) != 0 {
		t.Fatalf("dismissed suggestion still shows: %+v", after.Suggestions)
	}
}
