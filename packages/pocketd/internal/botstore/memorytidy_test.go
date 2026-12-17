package botstore

import (
	"errors"
	"reflect"
	"slices"
	"testing"
	"time"
)

const (
	dayMs   = int64(24 * time.Hour / time.Millisecond)
	tonight = 100 * dayMs
)

// tidyFixture is a bot whose memory is five facts from before today, three of them kept, and tonight's tidy-up open.
type tidyFixture struct {
	*fixture
	bot                                       Bot
	flaky, fixed, never, dont, node, archived Fact
}

func newTidyFixture(t *testing.T) tidyFixture {
	t.Helper()
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	x := tidyFixture{fixture: f, bot: b}
	x.flaky = f.remember(t, b.ID, "login.spec.ts is flaky: about 1 run in 6 on main", tonight-10*dayMs)
	x.fixed = f.remember(t, b.ID, "login.spec.ts was fixed by PR #418", tonight-9*dayMs)
	x.never = f.remember(t, b.ID, "Never merge without asking", tonight-8*dayMs)
	x.dont = f.remember(t, b.ID, "Don't merge even when CI is green", tonight-7*dayMs)
	x.node = f.remember(t, b.ID, "CI uses Node 18", tonight-6*dayMs)
	x.archived = f.remember(t, b.ID, "Renovate opens PRs on Mondays", tonight-5*dayMs)
	for _, k := range []*Fact{&x.never, &x.dont, &x.node} {
		x.keep(t, k, tonight-4*dayMs)
	}
	if err := f.s.SetFact(b.ID, x.archived.ID, FactSet{State: FactArchived}, tonight-4*dayMs); err != nil {
		t.Fatal(err)
	}
	x.open(t)
	return x
}

func (x tidyFixture) keep(t *testing.T, f *Fact, at int64) {
	t.Helper()
	if err := x.s.SetFact(x.bot.ID, f.ID, FactSet{State: FactKept}, at); err != nil {
		t.Fatal(err)
	}
	f.State, f.ChangedAt = FactKept, at
}

// open opens tonight's tidy-up, offering every fact there is now.
func (x tidyFixture) open(t *testing.T) {
	t.Helper()
	var offered []string
	for _, f := range x.facts(t) {
		offered = append(offered, f.ID)
	}
	x.openOffering(t, offered...)
}

func (x tidyFixture) openOffering(t *testing.T, offered ...string) {
	t.Helper()
	if err := x.s.SetTidyNight(x.bot.ID, "2026-12-07", TidyAsked, tonight, offered); err != nil {
		t.Fatal(err)
	}
}

func (x tidyFixture) facts(t *testing.T) []Fact {
	t.Helper()
	facts, _, err := x.s.Memory(x.bot.ID)
	if err != nil {
		t.Fatal(err)
	}
	return facts
}

func (x tidyFixture) tidy(t *testing.T, tidy Tidy) error {
	t.Helper()
	_, err := x.s.ApplyTidy(x.bot.ID, tidy, tonight)
	return err
}

func (x tidyFixture) standard() Tidy {
	return Tidy{
		Merge: []Merge{
			{IDs: []string{x.flaky.ID, x.fixed.ID}, Text: "login.spec.ts was flaky (1 in 6) until PR #418 fixed it; flag it if it fails again"},
			{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge, even when CI is green; ask first"},
		},
		Archive: []string{x.node.ID},
	}
}

func texts(facts []Fact) []string {
	var out []string
	for _, f := range facts {
		out = append(out, f.Text)
	}
	slices.Sort(out)
	return out
}

// The whole tidy-up is one history entry, whatever the lines it touched, and MEMORY.md follows it.
func TestATidyUpMergesAndArchivesAsOneHistoryEntry(t *testing.T) {
	x := newTidyFixture(t)
	before := len(x.history(t, x.bot.ID))
	got, err := x.s.ApplyTidy(x.bot.ID, x.standard(), tonight)
	if err != nil || got.Merged != 2 || got.Archived != 1 {
		t.Fatalf("tidy = %+v, %v", got, err)
	}
	want := []string{
		"CI uses Node 18", "Never merge, even when CI is green; ask first", "Renovate opens PRs on Mondays",
		"login.spec.ts was flaky (1 in 6) until PR #418 fixed it; flag it if it fails again",
	}
	if got := texts(x.facts(t)); !slices.Equal(got, want) {
		t.Fatalf("facts = %q, want %q", got, want)
	}
	if got := x.memoryFile(t, x.bot.ID); got != "- Never merge, even when CI is green; ask first\n- login.spec.ts was flaky (1 in 6) until PR #418 fixed it; flag it if it fails again\n" &&
		got != "- login.spec.ts was flaky (1 in 6) until PR #418 fixed it; flag it if it fails again\n- Never merge, even when CI is green; ask first\n" {
		t.Fatalf("MEMORY.md = %q", got)
	}
	h := x.history(t, x.bot.ID)
	if len(h) != before+1 {
		t.Fatalf("history has %d entries, want %d: %+v", len(h), before+1, h)
	}
	e := h[0]
	if e.Change != ChangeTidied || e.Actor != ActorTidy || e.Text != "Tidied 3 lines: 2 merged, 1 moved to archive" || !e.Undoable || e.At != tonight {
		t.Fatalf("entry = %+v", e)
	}
	if len(e.Merged) != 2 || !slices.Equal(e.Merged[0].From, []string{x.flaky.Text, x.fixed.Text}) || e.Merged[0].Into != x.standard().Merge[0].Text ||
		!slices.Equal(e.Archived, []string{x.node.Text}) {
		t.Fatalf("entry detail = %+v", e)
	}
}

func TestATidyUpOfOneLineSaysLine(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.tidy(t, Tidy{Archive: []string{x.node.ID}}); err != nil {
		t.Fatal(err)
	}
	if got := x.history(t, x.bot.ID)[0].Text; got != "Tidied 1 line: 1 moved to archive" {
		t.Fatalf("text = %q", got)
	}
}

// One Undo puts every line back as it was: the same facts, states and ids, and no entry left.
func TestOneUndoPutsAllTheLinesOfATidyUpBackAsTheyWere(t *testing.T) {
	x := newTidyFixture(t)
	before, historyBefore, file := x.facts(t), x.history(t, x.bot.ID), x.memoryFile(t, x.bot.ID)
	if err := x.tidy(t, x.standard()); err != nil {
		t.Fatal(err)
	}
	if err := x.s.UndoMemory(x.bot.ID, x.history(t, x.bot.ID)[0].ID, tonight+1); err != nil {
		t.Fatal(err)
	}
	after := x.facts(t)
	if !slices.Equal(after, before) {
		t.Fatalf("facts = %+v, want %+v", after, before)
	}
	if h := x.history(t, x.bot.ID); !reflect.DeepEqual(h, historyBefore) {
		t.Fatalf("history = %+v, want %+v", h, historyBefore)
	}
	if got := x.memoryFile(t, x.bot.ID); got != file {
		t.Fatalf("MEMORY.md = %q, want %q", got, file)
	}
}

// Undo works on the latest change to each fact: once a merged line is changed, the tidy-up can't be taken back whole.
func TestATidyUpCantBeUndoneOnceOneOfItsLinesChanged(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.tidy(t, x.standard()); err != nil {
		t.Fatal(err)
	}
	var merged Fact
	for _, f := range x.facts(t) {
		if f.Text == "Never merge, even when CI is green; ask first" {
			merged = f
		}
	}
	if err := x.s.SetFact(x.bot.ID, merged.ID, FactSet{Text: "Never merge; ask first"}, tonight+1); err != nil {
		t.Fatal(err)
	}
	h := x.history(t, x.bot.ID)
	var tidy MemoryEntry
	for _, e := range h {
		if e.Change == ChangeTidied {
			tidy = e
		}
	}
	if tidy.Undoable {
		t.Fatalf("entry = %+v, want it not undoable", tidy)
	}
	if err := x.s.UndoMemory(x.bot.ID, tidy.ID, tonight+2); !errors.Is(err, ErrNotLatest) {
		t.Fatalf("undo = %v", err)
	}
}

// What a tidy-up leaves alone: lines already archived, lines the owner changed within the day, New lines it would
// archive, and lines it doesn't name rightly. A refused tidy-up changes nothing.
func TestATidyUpLeavesAloneWhatItMustAndAppliesNothingWhenRefused(t *testing.T) {
	x := newTidyFixture(t)
	x.keep(t, &x.flaky, tonight-dayMs/2)
	fresh := x.remember(t, x.bot.ID, "Staging is at staging.acme.dev", tonight-dayMs/2)
	cases := map[string]Tidy{
		"archived line merged":               {Merge: []Merge{{IDs: []string{x.archived.ID, x.node.ID}, Text: "CI facts"}}},
		"archived line archived":             {Archive: []string{x.archived.ID}},
		"line the owner changed today":       {Archive: []string{x.flaky.ID}},
		"merge with a line changed today":    {Merge: []Merge{{IDs: []string{x.flaky.ID, x.fixed.ID}, Text: "login.spec.ts is fixed"}}},
		"New line archived":                  {Archive: []string{fresh.ID}},
		"line that does not exist":           {Archive: []string{"mem_nope"}},
		"line in two groups":                 {Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge"}}, Archive: []string{x.never.ID}},
		"line twice in one merge":            {Merge: []Merge{{IDs: []string{x.never.ID, x.never.ID}, Text: "Never merge"}}},
		"merge of one line":                  {Merge: []Merge{{IDs: []string{x.never.ID}, Text: "Never merge"}}},
		"merge to more than one line":        {Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "one\ntwo"}}},
		"merge to nothing":                   {Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: " "}}},
		"good merge beside a refused one":    {Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge"}, {IDs: []string{x.node.ID}, Text: "x"}}},
		"good archive beside a refused line": {Archive: []string{x.node.ID, x.archived.ID}},
	}
	for name, tidy := range cases {
		t.Run(name, func(t *testing.T) {
			facts, history, file := x.facts(t), x.history(t, x.bot.ID), x.memoryFile(t, x.bot.ID)
			if err := x.tidy(t, tidy); !errors.Is(err, ErrBadTidy) {
				t.Fatalf("tidy = %v, want ErrBadTidy", err)
			}
			if got := x.facts(t); !slices.Equal(got, facts) || !reflect.DeepEqual(x.history(t, x.bot.ID), history) || x.memoryFile(t, x.bot.ID) != file {
				t.Fatalf("a refused tidy-up changed the memory: %+v", got)
			}
			if _, state, _, _ := x.s.TidyNight(x.bot.ID); state != TidyAsked {
				t.Fatalf("a refused tidy-up used the night up: %q", state)
			}
		})
	}
}

// A tidy-up may touch only the lines the night offered: one saved since, or one deferred for the owner's edit, is refused
// though it is eligible now.
func TestATidyUpRefusesALineTheNightDidNotOffer(t *testing.T) {
	x := newTidyFixture(t)
	x.openOffering(t, x.never.ID, x.dont.ID, x.flaky.ID, x.fixed.ID)
	for name, tidy := range map[string]Tidy{
		"archived": {Archive: []string{x.node.ID}},
		"merged":   {Merge: []Merge{{IDs: []string{x.never.ID, x.node.ID}, Text: "Never merge"}}},
		"in a mix": {Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge"}}, Archive: []string{x.node.ID}},
	} {
		if err := x.tidy(t, tidy); !errors.Is(err, ErrBadTidy) {
			t.Errorf("%s: tidy = %v, want ErrBadTidy", name, err)
		}
	}
	if err := x.tidy(t, Tidy{Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge"}}}); err != nil {
		t.Fatalf("what was offered: %v", err)
	}
}

// A merge that takes in a New line gives a New line, so the owner still gets to keep or archive what it says.
func TestAMergeThatTakesInANewLineIsNewAndComesFromTheOldestOne(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.tidy(t, Tidy{Merge: []Merge{{IDs: []string{x.fixed.ID, x.flaky.ID}, Text: "login.spec.ts was flaky until PR #418"}}}); err != nil {
		t.Fatal(err)
	}
	var merged Fact
	for _, f := range x.facts(t) {
		if f.Text == "login.spec.ts was flaky until PR #418" {
			merged = f
		}
	}
	if merged.State != FactNew || merged.SourceLabel != "home chat" || merged.CreatedAt != x.flaky.CreatedAt || merged.ChangedAt != tonight {
		t.Fatalf("merged = %+v", merged)
	}
}

// A merge of kept lines gives a kept one.
func TestAMergeOfKeptLinesIsKept(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.tidy(t, Tidy{Merge: []Merge{{IDs: []string{x.never.ID, x.dont.ID}, Text: "Never merge"}}}); err != nil {
		t.Fatal(err)
	}
	for _, f := range x.facts(t) {
		if f.Text == "Never merge" && f.State != FactKept {
			t.Fatalf("merged = %+v", f)
		}
	}
}

// A tidy-up needs the night open, and uses it up: a bot asked once a night can't tidy twice.
func TestATidyUpNeedsTheNightOpenAndUsesItUp(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.s.SetTidyNight(x.bot.ID, "2026-12-07", TidyDone, tonight, nil); err != nil {
		t.Fatal(err)
	}
	if err := x.tidy(t, x.standard()); !errors.Is(err, ErrNoTidyOpen) {
		t.Fatalf("tidy on a night with none open = %v", err)
	}
	x.open(t)
	if err := x.tidy(t, Tidy{Archive: []string{x.node.ID}}); err != nil {
		t.Fatal(err)
	}
	if err := x.tidy(t, Tidy{Archive: []string{x.never.ID}}); !errors.Is(err, ErrNoTidyOpen) {
		t.Fatalf("second tidy = %v", err)
	}
	if night, state, at, _ := x.s.TidyNight(x.bot.ID); night != "2026-12-07" || state != TidyDone || at != tonight {
		t.Fatalf("night = %q %q %d", night, state, at)
	}
}

func TestATidyUpThatChangesNothingRecordsNothingButUsesTheNightUp(t *testing.T) {
	x := newTidyFixture(t)
	before := len(x.history(t, x.bot.ID))
	got, err := x.s.ApplyTidy(x.bot.ID, Tidy{}, tonight)
	if err != nil || got != (Tidied{}) || len(x.history(t, x.bot.ID)) != before {
		t.Fatalf("tidy = %+v, %v, history %d", got, err, len(x.history(t, x.bot.ID)))
	}
	if _, state, _, _ := x.s.TidyNight(x.bot.ID); state != TidyDone {
		t.Fatalf("state = %q", state)
	}
}

// The lines of a tidy-up don't show in History or fill its 200: it is one entry.
func TestATidyUpTakesOneOfTheTwoHundredHistoryEntries(t *testing.T) {
	x := newTidyFixture(t)
	for i := range MemoryHistoryShown {
		x.remember(t, x.bot.ID, "fact "+string(rune('a'+i%26))+string(rune('a'+i/26)), tonight-dayMs/4)
	}
	if err := x.tidy(t, x.standard()); err != nil {
		t.Fatal(err)
	}
	h := x.history(t, x.bot.ID)
	if len(h) != MemoryHistoryShown || h[0].Change != ChangeTidied || h[1].Change != ChangeAdded {
		t.Fatalf("history = %d entries, first %q then %q", len(h), h[0].Change, h[1].Change)
	}
}

// Only a tidy-up's own entry is undone, never one of its lines on its own.
func TestALineOfATidyUpIsNotUndoneOnItsOwn(t *testing.T) {
	x := newTidyFixture(t)
	if err := x.tidy(t, Tidy{Archive: []string{x.node.ID}}); err != nil {
		t.Fatal(err)
	}
	var id string
	if err := x.db.QueryRow(`SELECT id FROM bot_memory_history WHERE tidy_id != '' LIMIT 1`).Scan(&id); err != nil {
		t.Fatal(err)
	}
	if err := x.s.UndoMemory(x.bot.ID, id, tonight+1); !errors.Is(err, ErrUnknownEntry) {
		t.Fatalf("undo = %v", err)
	}
}

func TestTheLinesATidyUpMayTouchAreThoseNotArchivedAndNotChangedByTheOwnerToday(t *testing.T) {
	x := newTidyFixture(t)
	x.keep(t, &x.flaky, tonight-dayMs/2)
	var got []string
	for _, f := range TidyCandidates(x.facts(t), tonight) {
		got = append(got, f.Text)
	}
	slices.Sort(got)
	want := []string{x.node.Text, x.dont.Text, x.never.Text, x.fixed.Text}
	slices.Sort(want)
	if !slices.Equal(got, want) {
		t.Fatalf("candidates = %q, want %q", got, want)
	}
}

func TestABotsTidyNightIsKeptAndGoesWithTheBot(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	if night, state, _, err := f.s.TidyNight(b.ID); err != nil || night != "" || state != "" {
		t.Fatalf("night = %q %q, %v", night, state, err)
	}
	if err := f.s.SetTidyNight(b.ID, "2026-12-06", TidyDone, 5, nil); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetTidyNight(b.ID, "2026-12-07", TidyAsked, 9, nil); err != nil {
		t.Fatal(err)
	}
	if night, state, at, _ := f.s.TidyNight(b.ID); night != "2026-12-07" || state != TidyAsked || at != 9 {
		t.Fatalf("night = %q %q %d", night, state, at)
	}
	if err := f.s.DeleteBot(b.ID); err != nil {
		t.Fatal(err)
	}
	if night, state, _, err := f.s.TidyNight(b.ID); err != nil || night != "" || state != "" {
		t.Fatalf("after the bot is deleted, night = %q %q, %v", night, state, err)
	}
}
