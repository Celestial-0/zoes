package botstore

import (
	"errors"
	"reflect"
	"strings"
	"testing"
)

func TestAStarterSoulOpensWithTheJobAsItsFirstParagraph(t *testing.T) {
	soul := string(StarterSoul("Watch our search rankings every morning\nand tell me what moved."))
	first, rest, ok := strings.Cut(soul, "\n\n")
	if !ok || first != "Watch our search rankings every morning and tell me what moved." {
		t.Fatalf("first paragraph = %q", first)
	}
	if !strings.HasPrefix(rest, "## How I work") || !strings.HasSuffix(soul, "\n") {
		t.Fatalf("soul = %q", soul)
	}
}

func TestAStarterSoulWithNoJobSaysTheFirstChatWritesIt(t *testing.T) {
	first, _, _ := strings.Cut(string(StarterSoul("  ")), "\n\n")
	if first != noJob {
		t.Fatalf("first paragraph = %q", first)
	}
}

func TestAnUpdateChangesOnlyWhatThePatchNames(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Project: "p1", Model: "sonnet", Tools: []string{"Read"}, Avatar: "fox", Access: "edits"})
	name, model, paused := "Ranger", "opus", true
	got, err := f.s.UpdateBot(b.ID, BotPatch{Name: &name, Model: &model, Paused: &paused})
	if err != nil {
		t.Fatal(err)
	}
	again, err := f.s.Bot(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if again.Name != "Ranger" || again.Model != "opus" || !again.Paused || again.Project != "p1" || again.Avatar != "fox" ||
		again.Access != "edits" || !reflect.DeepEqual(again.Tools, []string{"Read"}) {
		t.Fatalf("bot = %+v", again)
	}
	if !reflect.DeepEqual(got, again) {
		t.Fatalf("UpdateBot gave %+v, the store holds %+v", got, again)
	}
}

func TestAnUpdateCanGiveEveryToolBackOrTakeThemAll(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Tools: []string{"Read"}})
	var all []string
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Tools: &all}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Tools != nil {
		t.Fatalf("tools = %#v, want nil (every tool)", again.Tools)
	}
	none := []string{}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Tools: &none}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Tools == nil || len(again.Tools) != 0 {
		t.Fatalf("tools = %#v, want an empty list (no tool)", again.Tools)
	}
}

func TestAnUpdateToNoProjectClearsTheProject(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Project: "p1"})
	none := ""
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Project: &none}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Project != "" {
		t.Fatalf("project = %q", again.Project)
	}
}

func TestRenamingABotToAnotherBotsNameIsRefusedButItsOwnNameInAnotherCaseIsNot(t *testing.T) {
	f := newStore(t)
	scout := f.bot(t, Bot{Name: "Scout"})
	f.bot(t, Bot{Name: "Ranger"})
	taken := "ranger"
	if _, err := f.s.UpdateBot(scout.ID, BotPatch{Name: &taken}); !errors.Is(err, ErrNameTaken) {
		t.Fatalf("err = %v, want ErrNameTaken", err)
	}
	own := "SCOUT"
	if got, err := f.s.UpdateBot(scout.ID, BotPatch{Name: &own}); err != nil || got.Name != "SCOUT" {
		t.Fatalf("got %+v, %v", got, err)
	}
}

func TestAnUpdateWithABadAccessOrIdentityChangesNothing(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	name, access, identity, blank := "Ranger", "settings", "someone", " "
	for _, p := range []BotPatch{{Name: &name, Access: &access}, {Name: &name, GitHubIdentity: &identity}, {Name: &blank}} {
		if _, err := f.s.UpdateBot(b.ID, p); err == nil {
			t.Fatalf("patch %+v was taken", p)
		}
	}
	if again, _ := f.s.Bot(b.ID); again.Name != "Scout" || again.Access != "ask" || again.GitHubIdentity != "" {
		t.Fatalf("bot = %+v", again)
	}
}

func TestUpdatingABotThatIsGoneIsUnknown(t *testing.T) {
	f := newStore(t)
	name := "Ranger"
	if _, err := f.s.UpdateBot("bot_gone", BotPatch{Name: &name}); !errors.Is(err, ErrUnknown) {
		t.Fatalf("err = %v, want ErrUnknown", err)
	}
}

// A bot made with skills has them approved as made, so its first run loads them.
func TestABotMadeWithSkillsHasThemApprovedAsMade(t *testing.T) {
	f := newStore(t)
	b, err := f.s.CreateBot(Bot{Name: "Scout"}, StarterSoul(""), map[string][]byte{"seo/SKILL.md": []byte("x")}, 1)
	if err != nil {
		t.Fatal(err)
	}
	got, err := f.s.Skills(b.ID)
	if err != nil || len(got) != 1 || got[0] != (Skill{Name: "seo", Sha: SkillSHA([]byte("x")), Approved: true}) {
		t.Fatalf("skills = %+v, %v", got, err)
	}
}

// A switch of harness drops the model and effort it doesn't name, which named the old harness's; the workers' list
// is kept as given, and an empty one is the bot's own harness again.
func TestAHarnessSwitchDropsTheOldHarnesssModelAndKeepsTheWorkers(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Model: "opus", Effort: "max", Access: "edits"})
	if b.Harness() != "claude" || !reflect.DeepEqual(b.WorkerHarnesses(), []string{"claude"}) {
		t.Fatalf("a new bot runs on %q, its workers on %q", b.Harness(), b.WorkerHarnesses())
	}
	codex, workers := "codex", []string{"codex", "claude"}
	got, err := f.s.UpdateBot(b.ID, BotPatch{Agent: &codex, Workers: &workers})
	if err != nil {
		t.Fatal(err)
	}
	again, _ := f.s.Bot(b.ID)
	if again.Agent != "codex" || again.Model != "" || again.Effort != "" || !reflect.DeepEqual(again.Workers, workers) || !reflect.DeepEqual(got, again) {
		t.Fatalf("bot = %+v", again)
	}
	model, none := "gpt-5.5", []string{}
	if again, err = f.s.UpdateBot(b.ID, BotPatch{Model: &model, Workers: &none}); err != nil {
		t.Fatal(err)
	}
	if again.Model != "gpt-5.5" || !reflect.DeepEqual(again.WorkerHarnesses(), []string{"codex"}) {
		t.Fatalf("bot = %+v, workers %q", again, again.WorkerHarnesses())
	}
	claude := "claude"
	if again, err = f.s.UpdateBot(b.ID, BotPatch{Agent: &claude, Model: &model}); err != nil || again.Model != "gpt-5.5" {
		t.Fatalf("a switch that names its model keeps it: %+v, %v", again, err)
	}
}
