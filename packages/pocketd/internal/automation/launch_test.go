package automation

import (
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

func TestAnAutomationWithoutAccessOrWorktreeRunsInItsFolderOnTheAgentsSettings(t *testing.T) {
	s := Spec(proto.Automation{Folder: "/r", Provider: "claude", Prompt: "p"}, "abcdef12-3456")
	if s.Checkout.Worktree != "/r" || s.Checkout.New != nil || s.Access != "settings" {
		t.Fatalf("%+v", s)
	}
}

func TestAnAutomationOfAnAgentFollowedOnlyInItsChatStartsAsOne(t *testing.T) {
	for provider, chat := range map[string]bool{"claude": false, "codex": false, "cursor": true, "grok": true, "opencode": true, "pi": true, "omp": true, "fx": true, "hermes": true, "antigravity": true, "copilot": true, "kimi": true, "cline": true, "vibe": true} {
		if s := Spec(proto.Automation{Folder: "/r", Provider: provider, Prompt: "p"}, "abcdef12-3456"); s.Chat != chat {
			t.Errorf("%s: chat %v", provider, s.Chat)
		}
	}
}

func TestAnAutomationInANewWorktreeStartsEachRunInOneNamedFromThePrompt(t *testing.T) {
	s := Spec(proto.Automation{Folder: "/r", Provider: "codex", Prompt: "p", Access: "edits", NewWorktree: true}, "abcdef12-3456")
	if s.Checkout.Worktree != "" || s.Checkout.New == nil || s.Checkout.New.Name != "automation-abcdef12" || !s.Checkout.New.AutoName || s.Access != "edits" {
		t.Fatalf("%+v %+v", s, s.Checkout.New)
	}
}

func TestAnAutomationStartsEachRunOnItsModelAndEffortAndBranchesOffItsBase(t *testing.T) {
	s := Spec(proto.Automation{Folder: "/r", Provider: "claude", Prompt: "p", NewWorktree: true, Base: "develop", Model: "opus", Effort: "high"}, "abcdef12-3456")
	if s.Model != "opus" || s.Effort != "high" || s.Checkout.New == nil || s.Checkout.New.Base != "develop" {
		t.Fatalf("%+v %+v", s, s.Checkout.New)
	}
	if s := Spec(proto.Automation{Folder: "/r", Provider: "claude", Prompt: "p", Base: "develop"}, "abcdef12-3456"); s.Checkout.Worktree != "/r" || s.Checkout.New != nil {
		t.Fatalf("a run in the folder has no base: %+v", s)
	}
}

// A bot's automation starts a new automation run of that bot, approved by whoever turned it on (the owner if nobody).
func TestABotsAutomationStartsANewRunOfItsBotApprovedByWhoeverTurnedItOn(t *testing.T) {
	s := Spec(proto.Automation{ID: "au1", Folder: "/r", Provider: "claude", Prompt: "p", BotID: "bot_pm", EnabledBy: "owner"}, "abcdef12-3456")
	if s.Bot == nil || s.Bot.ID != "bot_pm" || s.Bot.Kind != botstore.KindAutomation || s.Bot.Automation != "au1" || s.Bot.Approver != "owner" || s.Bot.Run != "" {
		t.Fatalf("%+v", s.Bot)
	}
	if s := Spec(proto.Automation{ID: "au1", Folder: "/r", Provider: "claude", Prompt: "p", BotID: "bot_pm"}, "abcdef12-3456"); s.Bot == nil || s.Bot.Approver != botstore.Owner {
		t.Fatalf("a run now of one never turned on: %+v", s.Bot)
	}
	if s := Spec(proto.Automation{ID: "au1", Folder: "/r", Provider: "claude", Prompt: "p"}, "abcdef12-3456"); s.Bot != nil {
		t.Fatalf("an automation that is no bot's ran as one: %+v", s.Bot)
	}
}

// A bot's run is no broader than the automation's access nor the bot's own; with no access of its own it is the bot's.
func TestABotsAutomationRunsAtTheStricterOfItsAccessAndTheBots(t *testing.T) {
	for _, c := range []struct{ automation, bot, want string }{
		{"full", "edits", "edits"},
		{"ask", "full", "ask"},
		{"", "auto", "auto"},
		{"edits", "edits", "edits"},
	} {
		a := proto.Automation{ID: "au1", Folder: "/r", Provider: "claude", Prompt: "p", Access: c.automation, BotID: "bot_pm"}
		if got := AsBot(Spec(a, "abcdef12-3456"), a, botstore.Bot{ID: "bot_pm", Access: c.bot}).Access; got != c.want {
			t.Errorf("automation %q, bot %q: ran at %q, want %q", c.automation, c.bot, got, c.want)
		}
	}
}

// A wake saved on one harness follows its bot to another, without the old harness's model and effort.
func TestABotsWakeRunsOnTheHarnessItsBotRunsOnNow(t *testing.T) {
	a := proto.Automation{ID: "au1", Folder: "/r", Provider: "claude", Model: "opus", Effort: "high", Prompt: "p", BotID: "bot_pm"}
	for _, c := range []struct {
		bot                     botstore.Bot
		provider, model, effort string
		chat                    bool
	}{
		{botstore.Bot{Agent: "codex"}, "codex", "", "", true},
		{botstore.Bot{Agent: "codex", Model: "gpt-5", Effort: "low"}, "codex", "gpt-5", "low", true},
		{botstore.Bot{}, "claude", "opus", "high", false},
	} {
		got := AsBot(Spec(a, "abcdef12-3456"), a, c.bot)
		if got.Provider != c.provider || got.Model != c.model || got.Effort != c.effort || got.Chat != c.chat {
			t.Errorf("bot on %q: ran %s %q %q chat=%v", c.bot.Agent, got.Provider, got.Model, got.Effort, got.Chat)
		}
	}
}
