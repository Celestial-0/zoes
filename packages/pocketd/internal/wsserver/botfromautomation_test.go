package wsserver

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

// Turning an automation into a bot: the bot takes its prompt as the soul's first draft and its project, and the
// automation becomes the bot's wake, once.
func TestABotMadeFromAnAutomationTakesItsPromptAndMakesItItsWake(t *testing.T) {
	h, autos := automationBotsHost(t)
	prompt := "Label each new GitHub issue."
	auto, err := autos.Save(proto.Automation{Name: "Triage new GitHub issues", Prompt: prompt, Provider: "claude", Folder: h.project,
		Schedule: proto.Schedule{Kind: "interval", EveryMin: 60}, Enabled: true}, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	checkTurnedIntoBot(t, h, autos, auto, prompt)
}

// An automation in one of a project's worktrees makes a bot of that project.
func TestABotMadeFromAnAutomationInAWorktreeTakesItsProject(t *testing.T) {
	h, autos := automationBotsHost(t)
	tree, gitdir := filepath.Join(t.TempDir(), "repo-wt"), filepath.Join(h.project, ".git", "worktrees", "wt")
	for _, dir := range []string{gitdir, tree} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(gitdir, "commondir"), []byte("../.."), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(tree, ".git"), []byte("gitdir: "+gitdir), 0o644); err != nil {
		t.Fatal(err)
	}
	auto, err := autos.Save(proto.Automation{Name: "Lint", Prompt: "Lint it.", Provider: "claude", Folder: tree,
		Schedule: proto.Schedule{Kind: "interval", EveryMin: 60}}, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Linter", "automationId": auto.ID}); m["type"] != "ack" {
		t.Fatalf("create = %v", m)
	}
	if b := h.bot("Linter"); b.Project == "" {
		t.Fatalf("bot %+v has no project", b)
	}
}

func automationBotsHost(t *testing.T) (*botsHost, *automation.Store) {
	var autos *automation.Store
	h := newBotsHost(t, func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "autos.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		for _, p := range s.Registry.Load().Projects {
			if err := reg.AddProject(p, nil); err != nil {
				t.Fatal(err)
			}
		}
		if autos, err = automation.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		s.Automations, s.Scheduler = autos, &automation.Scheduler{Store: autos, Now: time.Now}
	})
	return h, autos
}

func checkTurnedIntoBot(t *testing.T, h *botsHost, autos *automation.Store, auto proto.Automation, prompt string) {
	t.Helper()
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Issue Triage", "avatar": "face:wink:slate", "automationId": auto.ID}); m["type"] != "ack" {
		t.Fatalf("create = %v", m)
	}
	b := h.bot("Issue Triage")
	if wake, _ := autos.Automation(auto.ID); wake.BotID != b.ID || b.Project == "" || b.Avatar != "face:wink:slate" {
		t.Fatalf("bot %+v, automation's bot %q", b, wake.BotID)
	}
	if soul, err := os.ReadFile(filepath.Join(h.store.Dir(b.ID), "SOUL.md")); err != nil || !strings.HasPrefix(string(soul), prompt) {
		t.Fatalf("SOUL.md = %q, %v", soul, err)
	}
	if m := h.ask("c2", map[string]any{"type": "bot.create", "name": "Twice", "automationId": auto.ID}); m["type"] != "error" {
		t.Fatalf("a wake made into a bot again = %v", m)
	}
	if m := h.ask("c3", map[string]any{"type": "bot.create", "name": "Gone", "automationId": "auto_gone"}); m["type"] != "error" {
		t.Fatalf("a gone automation = %v", m)
	}
	if bots, _ := h.store.Bots(); len(bots) != 1 {
		t.Fatalf("bots = %+v, want only Issue Triage", bots)
	}
}

// An automation on a harness that runs bots becomes a bot on it; one on a harness that runs none isn't turned into
// one. Deleting a bot deletes its wakes.
func TestAnAutomationBecomesABotOnItsHarnessAndItsWakeGoesWithTheBot(t *testing.T) {
	h, autos := automationBotsHost(t)
	every := proto.Schedule{Kind: "interval", EveryMin: 60}
	codex, err := autos.Save(proto.Automation{Name: "Audit", Prompt: "Audit deps.", Provider: "codex", Folder: h.project, Schedule: every}, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	pi, err := autos.Save(proto.Automation{Name: "Tidy", Prompt: "Tidy up.", Provider: "pi", Folder: h.project, Schedule: every}, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	if m := h.ask("c0", map[string]any{"type": "bot.create", "name": "Tidier", "automationId": pi.ID}); m["type"] != "error" {
		t.Fatalf("a Pi automation = %v", m)
	}
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Auditor", "automationId": codex.ID}); m["type"] != "ack" {
		t.Fatalf("a Codex automation = %v", m)
	}
	if b := h.bot("Auditor"); b.Agent != "codex" {
		t.Fatalf("bot = %+v", b)
	}
	claude, err := autos.Save(proto.Automation{Name: "Lint", Prompt: "Lint it.", Provider: "claude", Folder: h.project, Schedule: every}, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	if m := h.ask("c2", map[string]any{"type": "bot.create", "name": "Linter", "automationId": claude.ID}); m["type"] != "ack" {
		t.Fatalf("create = %v", m)
	}
	if m := h.ask("c3", map[string]any{"type": "bot.delete", "botId": h.bot("Linter").ID}); m["type"] != "ack" {
		t.Fatalf("delete = %v", m)
	}
	if _, ok := autos.Automation(claude.ID); ok {
		t.Fatal("the deleted bot's wake is still there")
	}
	if _, ok := autos.Automation(codex.ID); !ok {
		t.Fatal("another bot's wake went with the deleted one")
	}
}
