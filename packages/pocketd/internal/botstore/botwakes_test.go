package botstore

import (
	"os"
	"reflect"
	"testing"
)

func TestABotKeepsTheHandOffRulesItWasGivenAndTellsTheSenderWhatItTakes(t *testing.T) {
	f := newStore(t)
	dep := f.bot(t, Bot{Name: "Dep Review", Access: "edits"})
	ci := f.bot(t, Bot{Name: "CI Watch", Access: "edits"})
	rules := []BotWake{{From: dep.ID, About: "a test that fails after a bump", AnswerWithinHours: 24, Enabled: true}}
	if _, err := f.s.UpdateBot(ci.ID, BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	got, err := f.s.Bot(ci.ID)
	if err != nil || !reflect.DeepEqual(got.BotWakes, rules) {
		t.Fatalf("rules = %+v, %v; want %+v", got.BotWakes, err, rules)
	}
	takers, err := f.s.TakersFrom(dep.ID)
	if err != nil || len(takers) != 1 || takers[0].Bot.ID != ci.ID || takers[0].About != rules[0].About {
		t.Fatalf("takers = %+v, %v", takers, err)
	}
	rules[0].Enabled = false
	if _, err := f.s.UpdateBot(ci.ID, BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	if takers, _ := f.s.TakersFrom(dep.ID); len(takers) != 0 {
		t.Fatalf("a rule that is off still tells the sender: %+v", takers)
	}
	if others, _ := f.s.TakersFrom(ci.ID); len(others) != 0 {
		t.Fatalf("takers from the taker = %+v", others)
	}
}

func TestAHandOffRuleNeedsAnotherBotThatIsHereAnAboutAndAWaitInRange(t *testing.T) {
	f := newStore(t)
	dep := f.bot(t, Bot{Name: "Dep Review", Access: "edits"})
	ci := f.bot(t, Bot{Name: "CI Watch", Access: "edits"})
	ok := BotWake{From: dep.ID, About: "tests", AnswerWithinHours: 24, Enabled: true}
	bad := map[string][]BotWake{
		"itself":         {{From: ci.ID, About: "tests", AnswerWithinHours: 24}},
		"no sender":      {{About: "tests", AnswerWithinHours: 24}},
		"gone":           {{From: "bot_gone", About: "tests", AnswerWithinHours: 24}},
		"no about":       {{From: dep.ID, About: " ", AnswerWithinHours: 24}},
		"no wait":        {{From: dep.ID, About: "tests"}},
		"a month":        {{From: dep.ID, About: "tests", AnswerWithinHours: 720}},
		"a sender twice": {ok, ok},
	}
	for name, rules := range bad {
		if _, err := f.s.UpdateBot(ci.ID, BotPatch{BotWakes: &rules}); err == nil {
			t.Errorf("%s: saved", name)
		}
	}
	if got, _ := f.s.Bot(ci.ID); len(got.BotWakes) != 0 {
		t.Fatalf("a refused patch left rules: %+v", got.BotWakes)
	}
}

func TestDeletingABotDropsTheRulesThatTookItsHandOffs(t *testing.T) {
	f := newStore(t)
	dep := f.bot(t, Bot{Name: "Dep Review", Access: "edits"})
	ci := f.bot(t, Bot{Name: "CI Watch", Access: "edits"})
	rules := []BotWake{{From: dep.ID, About: "tests", AnswerWithinHours: 24, Enabled: true}}
	if _, err := f.s.UpdateBot(ci.ID, BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DeleteBot(dep.ID); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(ci.ID); len(got.BotWakes) != 0 {
		t.Fatalf("rules = %+v", got.BotWakes)
	}
	name := "CI Watch 2"
	if _, err := f.s.UpdateBot(ci.ID, BotPatch{Name: &name}); err != nil {
		t.Fatal(err)
	}
}

func TestADeleteThatCantDropTheRulesKeepsTheBotAndItsFolder(t *testing.T) {
	f := newStore(t)
	dep := f.bot(t, Bot{Name: "Dep Review", Access: "edits"})
	ci := f.bot(t, Bot{Name: "CI Watch", Access: "edits"})
	rules := []BotWake{{From: dep.ID, About: "tests", AnswerWithinHours: 24, Enabled: true}}
	if _, err := f.s.UpdateBot(ci.ID, BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	if _, err := f.db.Exec(`CREATE TRIGGER refuse_rules BEFORE UPDATE OF bot_wakes ON bots BEGIN SELECT RAISE(ABORT, 'refused'); END`); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DeleteBot(dep.ID); err == nil {
		t.Fatal("the delete succeeded")
	}
	if _, err := f.s.Bot(dep.ID); err != nil {
		t.Fatalf("a refused delete left no bot: %v", err)
	}
	if _, err := os.Stat(BotDir(f.state, dep.ID)); err != nil {
		t.Fatalf("a refused delete left no folder: %v", err)
	}
}
