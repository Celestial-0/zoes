package launch

import (
	"strings"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
)

// A bot added to a group is told once, on its next turn, the group's folder; a member whose preamble the change
// left as it was, and a bot the change didn't touch, are told nothing.
func TestABotAddedToAGroupIsToldItsFolderOnItsNextTurn(t *testing.T) {
	b, s := storeBots(t)
	qa := mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"})
	dev := mustBot(t, s, botstore.Bot{Name: "Dev", Access: "auto"})
	loner := mustBot(t, s, botstore.Bot{Name: "Loner", Access: "auto"})
	g, err := s.CreateGroup(botstore.Group{Name: "Crew"}, []string{qa.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	for i, id := range []string{qa.ID, dev.ID, loner.ID} {
		_, run := launched(t, b, s, &bots.Bot{ID: id}, "auto")
		if err := s.Bind(run.ID, "t"+string(rune('1'+i)), "a"+string(rune('1'+i))); err != nil {
			t.Fatal(err)
		}
	}
	if got := b.TurnPrefix("t2"); got != "" {
		t.Fatalf("told %q before anything changed", got)
	}

	members := []string{qa.ID, dev.ID}
	_, touched, err := s.UpdateGroup(g.ID, botstore.GroupPatch{Members: &members})
	if err != nil {
		t.Fatal(err)
	}
	b.Regrouped(touched)

	got := b.TurnPrefix("t2")
	if !strings.HasPrefix(got, "Your instructions changed since this chat started:") || !strings.Contains(got, "## Group folders") || !strings.Contains(got, "- Crew: ") {
		t.Fatalf("told %q", got)
	}
	if strings.Contains(got, "## Rules for every bot") {
		t.Fatalf("told what didn't change: %q", got)
	}
	if again := b.TurnPrefix("t2"); again != "" {
		t.Fatalf("told twice: %q", again)
	}
	for _, term := range []string{"t1", "t3"} {
		if got := b.TurnPrefix(term); got != "" {
			t.Fatalf("%s, whose preamble didn't change, was told %q", term, got)
		}
	}
	b.Regrouped(nil) // nobody touched: nothing to do, no store read
}

// A bot whose session is live hears on its next turn that another bot now takes its hand-offs, and only that.
func TestASenderIsToldOnItsNextTurnThatABotNowTakesItsHandOffs(t *testing.T) {
	b, s := storeBots(t)
	pm := mustBot(t, s, botstore.Bot{Name: "PM", Access: "auto"})
	qa := mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"})
	_, run := launched(t, b, s, &bots.Bot{ID: pm.ID}, "auto")
	if err := s.Bind(run.ID, "t1", "a1"); err != nil {
		t.Fatal(err)
	}
	rules := []botstore.BotWake{{From: pm.ID, About: "failing tests", AnswerWithinHours: 24, Enabled: true}}
	if _, err := s.UpdateBot(qa.ID, botstore.BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	b.Regrouped([]string{pm.ID})

	got := b.TurnPrefix("t1")
	if !strings.HasPrefix(got, "Your instructions changed since this chat started:") || !strings.Contains(got, "- QA takes: failing tests") {
		t.Fatalf("told %q", got)
	}
	if strings.Contains(got, "## Rules for every bot") {
		t.Fatalf("told what didn't change: %q", got)
	}
}
