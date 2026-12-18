//go:build unix

package e2e

import (
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// workerPreamble is the preamble pocketd wrote for a worker run under home, "" while there is none.
func workerPreamble(home string) string {
	paths, _ := filepath.Glob(filepath.Join(home, "state", "bot-runs", "*", "preamble.md"))
	for _, p := range paths {
		if b, err := os.ReadFile(p); err == nil && strings.Contains(string(b), "## Rules for a worker") {
			return string(b)
		}
	}
	return ""
}

// A bot's fact reaches its worker as a quoted note and shows in the worker's activity; a correction the owner gives
// becomes a lesson that waits for them, refused for a one-off, and kept in the owner's wording once accepted; the
// owner can suggest one too.
func TestABotsFactReachesItsWorkerAndALessonWaitsForTheOwner(t *testing.T) {
	h := Start(t, launchReady(""), fakeGh)
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp remember {"text":"Times are in Vietnam time"}`)
	saidBy(phone, home, "remembered")

	phone.Prompt(home, `mcp delegate_task {"task":"open it","title":"Fix","project":"`+h.Repo+`"}`)
	phone.WaitFor("the delivery card", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "delivery"
	})
	if p := workerPreamble(h.Home); !strings.Contains(p, "## Notes of Scout") || !strings.Contains(p, "> Times are in Vietnam time") {
		t.Fatalf("worker preamble:\n%s", p)
	}
	activity := answerTo[proto.BotActivity](phone, "act", map[string]any{"type": "bot.activity", "botId": bot})
	if !slices.ContainsFunc(activity.Entries, func(e proto.ActivityEntry) bool {
		return e.Kind == proto.ActivityWorker && len(e.Recalled) == 1 && e.Recalled[0].Text == "Times are in Vietnam time" && e.Recalled[0].Source.Label == "home chat"
	}) {
		t.Fatalf("activity = %+v", activity.Entries)
	}

	phone.Prompt(home, "Skip the changelog just this once")
	saidBy(phone, home, "echo: Skip the changelog")
	phone.Prompt(home, `mcp suggest_memory {"text":"Skip the changelog","quote":"skip the changelog just this once"}`)
	saidBy(phone, home, "no lesson to keep")
	phone.Prompt(home, "From now on, always include a regression test for bug fixes.")
	saidBy(phone, home, "echo: From now on")
	phone.Prompt(home, `mcp suggest_memory {"text":"Every bug fix ships with a regression test","quote":"always include a regression test for bug fixes"}`)
	saidBy(phone, home, "draftId")
	var draft proto.DraftInfo
	phone.WaitFor("the lesson in the drafts", func(m Message) bool {
		var l proto.DraftList
		if m.Type != "draft.list" || json.Unmarshal([]byte(m.Raw), &l) != nil {
			return false
		}
		i := slices.IndexFunc(l.Drafts, func(d proto.DraftInfo) bool { return d.Kind == proto.DraftMemory && d.Status == proto.DraftOpen })
		if i >= 0 {
			draft = l.Drafts[i]
		}
		return i >= 0
	})
	if draft.Memory == nil || draft.Memory.Quote != "always include a regression test for bug fixes" {
		t.Fatalf("lesson = %+v", draft)
	}
	facts := func(id string) []string {
		mem := answerTo[proto.BotMemory](phone, id, map[string]any{"type": "bot.memory", "botId": bot})
		var out []string
		for _, f := range mem.Facts {
			out = append(out, f.State+": "+f.Text)
		}
		return out
	}
	if got := facts("m1"); slices.ContainsFunc(got, func(s string) bool { return strings.Contains(s, "regression") }) {
		t.Fatalf("an open lesson is in memory: %q", got)
	}
	edited := *draft.Memory
	edited.Text = "Bug fixes ship with a regression test"
	answerTo[Message](phone, "accept", map[string]any{"type": "draft.accept", "draftId": draft.ID, "edits": map[string]any{"memory": edited}})
	if got := facts("m2"); !slices.Contains(got, "kept: Bug fixes ship with a regression test") || slices.Contains(got, "new: Every bug fix ships with a regression test") {
		t.Fatalf("memory after accept: %q", got)
	}
	answerTo[Message](phone, "suggest", map[string]any{"type": "bot.memory.suggest", "botId": bot, "text": "Run lint before pushing", "quote": "always run lint before you push"})
	phone.WaitFor("the owner's lesson in the drafts", func(m Message) bool {
		return m.Type == "draft.list" && strings.Contains(m.Raw, `"text":"Run lint before pushing"`)
	})
	notes, _ := os.ReadFile(filepath.Join(h.Home, "state", "bots", bot, "MEMORY.md"))
	if !strings.Contains(string(notes), "- Bug fixes ship with a regression test\n") {
		t.Fatalf("MEMORY.md = %q", notes)
	}
}
