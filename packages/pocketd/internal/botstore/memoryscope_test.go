package botstore

import (
	"encoding/json"
	"errors"
	"slices"
	"strings"
	"testing"
)

func (f *fixture) rememberIn(t *testing.T, id, project, text string, now int64) Fact {
	t.Helper()
	fact, _, err := f.s.RememberIn(id, project, text, SourceChat, "home chat", now)
	if err != nil {
		t.Fatal(err)
	}
	return fact
}

func (f *fixture) recall(t *testing.T, id, project string) []string {
	t.Helper()
	got, err := f.s.Recall(id, project)
	if err != nil {
		t.Fatal(err)
	}
	return texts(got)
}

// A worker in Project A recalls A's convention and the bot's unscoped facts, never B's; one with no Project gets no
// Project's facts.
func TestAWorkerRecallsItsOwnProjectsFactsAndNoOtherProjects(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "UI", Projects: []string{"p1", "p2"}})
	f.rememberIn(t, b.ID, "p1", "Keep the sidebar on the left", 1)
	f.rememberIn(t, b.ID, "p2", "Keep the sidebar on the right", 2)
	f.remember(t, b.ID, "Times are in Vietnam time", 3)

	if got := f.recall(t, b.ID, "p1"); !slices.Equal(got, []string{"Keep the sidebar on the left", "Times are in Vietnam time"}) {
		t.Fatalf("A recalls %q", got)
	}
	if got := f.recall(t, b.ID, "p2"); slices.Contains(got, "Keep the sidebar on the left") {
		t.Fatalf("B recalls %q", got)
	}
	if got := f.recall(t, b.ID, ""); !slices.Equal(got, []string{"Times are in Vietnam time"}) {
		t.Fatalf("no Project recalls %q", got)
	}
}

// Another bot's run never recalls this bot's facts, scoped or not.
func TestAnotherBotRecallsNoneOfThisBotsFacts(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "UI", Projects: []string{"p1"}})
	other := f.bot(t, Bot{Name: "QA", Projects: []string{"p1"}})
	f.remember(t, b.ID, "Times are in Vietnam time", 1)
	f.rememberIn(t, b.ID, "p1", "Keep the sidebar on the left", 2)
	if got := f.recall(t, other.ID, "p1"); len(got) != 0 {
		t.Fatalf("other bot recalls %q", got)
	}
}

// What the owner edits or archives is what the next worker recalls.
func TestAnEditOrArchiveChangesWhatTheNextWorkerRecalls(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "UI", Projects: []string{"p1"}})
	edited := f.rememberIn(t, b.ID, "p1", "Keep the sidebar on the left", 1)
	archived := f.remember(t, b.ID, "Deploys are on Fridays", 2)
	if err := f.s.SetFact(b.ID, edited.ID, FactSet{Text: "Keep the sidebar collapsed"}, 3); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, archived.ID, FactSet{State: FactArchived}, 4); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, "p1"); !slices.Equal(got, []string{"Keep the sidebar collapsed"}) {
		t.Fatalf("recalls %q", got)
	}
}

// The owner scopes a fact to one of the bot's Projects or back to all, never to a Project the bot doesn't work in,
// and Undo puts the scope back.
func TestTheOwnerScopesAFactToOneOfTheBotsProjectsAndUndoPutsItBack(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "UI", Projects: []string{"p1"}})
	fact := f.remember(t, b.ID, "Keep the sidebar on the left", 1)
	p1, p2 := "p1", "p2"
	if err := f.s.SetFact(b.ID, fact.ID, FactSet{Project: &p2}, 2); !errors.Is(err, ErrNotBotProject) {
		t.Fatalf("scope to another Project = %v", err)
	}
	if err := f.s.SetFact(b.ID, fact.ID, FactSet{Project: &p1}, 3); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, ""); len(got) != 0 {
		t.Fatalf("no Project recalls %q", got)
	}
	if got := f.memoryFile(t, b.ID); got != "- Keep the sidebar on the left (only in Project p)\n" {
		t.Fatalf("MEMORY.md = %q", got)
	}
	if err := f.s.UndoMemory(b.ID, f.history(t, b.ID)[0].ID, 4); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, ""); !slices.Equal(got, []string{"Keep the sidebar on the left"}) {
		t.Fatalf("after undo, no Project recalls %q", got)
	}
}

// A tidy-up never merges facts of different Projects into one.
func TestATidyUpNeverMergesFactsOfDifferentProjects(t *testing.T) {
	a := Fact{ID: "mem_a", Text: "Left sidebar", State: FactKept, Project: "p1"}
	b := Fact{ID: "mem_b", Text: "Right sidebar", State: FactKept, Project: "p2"}
	_, err := planTidy(Tidy{Merge: []Merge{{IDs: []string{a.ID, b.ID}, Text: "Sidebar"}}}, []Fact{a, b}, 5)
	if !errors.Is(err, ErrBadTidy) {
		t.Fatalf("merge across Projects = %v", err)
	}
	b.Project = "p1"
	plan, err := planTidy(Tidy{Merge: []Merge{{IDs: []string{a.ID, b.ID}, Text: "Sidebar"}}}, []Fact{a, b}, 5)
	if err != nil || plan.merged[0].into.Project != "p1" {
		t.Fatalf("merge in one Project = %+v, %v", plan.merged, err)
	}
}

func (f *fixture) suggest(t *testing.T, id string, d MemoryDraft, now int64) Draft {
	t.Helper()
	draft, _, err := f.s.SuggestMemory(id, d, now)
	if err != nil {
		t.Fatal(err)
	}
	return draft
}

// A reusable correction makes an open lesson that is no fact yet; a one-off makes none.
func TestACorrectionMakesALessonThatIsNoFactUntilAcceptedAndAOneOffMakesNone(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev", Projects: []string{"p1"}})
	quote := "For this Project, always include a regression test for bug fixes"
	d := f.suggest(t, b.ID, MemoryDraft{Text: "Include a regression test with every bug fix", Quote: quote, Project: "p1"}, 1)
	if d.Kind != DraftMemory || d.Status != DraftOpen || d.Why != quote {
		t.Fatalf("lesson = %+v", d)
	}
	if got := f.recall(t, b.ID, "p1"); len(got) != 0 {
		t.Fatalf("an open lesson is recalled: %q", got)
	}
	if _, _, err := f.s.SuggestMemory(b.ID, MemoryDraft{Text: "Skip the regression test", Quote: "Skip it just this once"}, 2); !errors.Is(err, ErrOneOff) {
		t.Fatalf("one-off = %v", err)
	}
}

// A dismissed lesson stays out of memory, and the same feedback again brings back that lesson rather than a new one.
func TestADismissedLessonStaysOutOfMemoryAndRepeatedFeedbackMakesNoDuplicate(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev"})
	d := f.suggest(t, b.ID, MemoryDraft{Text: "Run lint before pushing", Quote: "always run lint before you push"}, 1)
	again, made, err := f.s.SuggestMemory(b.ID, MemoryDraft{Text: "run lint before pushing", Quote: "I said always run lint before you push"}, 2)
	if err != nil || made || again.ID != d.ID {
		t.Fatalf("again while open = %+v, %v, %v", again, made, err)
	}
	if err := f.s.DismissDraft(d.ID, 3); err != nil {
		t.Fatal(err)
	}
	if again, made, err = f.s.SuggestMemory(b.ID, MemoryDraft{Text: "Run lint before pushing", Quote: "always run lint before you push"}, 4); err != nil || made || again.ID != d.ID {
		t.Fatalf("again once dismissed = %+v, %v, %v", again, made, err)
	}
	if got := f.recall(t, b.ID, ""); len(got) != 0 {
		t.Fatalf("a dismissed lesson is recalled: %q", got)
	}
}

// Accepting an edited lesson keeps only the final wording, as a Kept fact a later worker recalls, and Undo takes it out.
func TestAnAcceptedEditKeepsOnlyTheFinalWordingAndUndoTakesItOut(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev", Projects: []string{"p1"}})
	d := f.suggest(t, b.ID, MemoryDraft{Text: "Add a regression test", Quote: "always include a regression test for bug fixes", Project: "p1"}, 1)
	edits := []byte(`{"memory":{"text":"Every bug fix ships with a regression test","project":"p1","quote":"always include a regression test for bug fixes"}}`)
	if _, err := f.s.AcceptDraft(d.ID, edits, 2); err != nil {
		t.Fatal(err)
	}
	facts, history, err := f.s.Memory(b.ID)
	if err != nil || !slices.Equal(texts(facts), []string{"Every bug fix ships with a regression test"}) || facts[0].State != FactKept || facts[0].Project != "p1" {
		t.Fatalf("memory = %+v, %v", facts, err)
	}
	if got := f.recall(t, b.ID, "p1"); !slices.Equal(got, []string{"Every bug fix ships with a regression test"}) {
		t.Fatalf("recalls %q", got)
	}
	if !strings.Contains(f.memoryFile(t, b.ID), "Every bug fix ships with a regression test") {
		t.Fatalf("MEMORY.md = %q", f.memoryFile(t, b.ID))
	}
	if err := f.s.UndoMemory(b.ID, history[0].ID, 3); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, "p1"); len(got) != 0 {
		t.Fatalf("after undo recalls %q", got)
	}
}

// A lesson that corrects a kept fact shows its previous wording; accepting it replaces that fact, and Undo puts the
// previous wording back.
func TestALessonThatCorrectsAFactReplacesItAndUndoRestoresThePreviousWording(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev"})
	old := f.remember(t, b.ID, "Indent with tabs", 1)
	d := f.suggest(t, b.ID, MemoryDraft{Text: "Indent with two spaces", Quote: "no, we always indent with two spaces", Replaces: old.ID}, 2)
	var body MemoryDraft
	if err := json.Unmarshal(d.Body, &body); err != nil || body.Previous != "Indent with tabs" {
		t.Fatalf("lesson body = %+v, %v", body, err)
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 3); err != nil {
		t.Fatal(err)
	}
	facts, history, _ := f.s.Memory(b.ID)
	if len(facts) != 1 || facts[0].ID != old.ID || facts[0].Text != "Indent with two spaces" || history[0].Change != ChangeEdited {
		t.Fatalf("memory = %+v, %+v", facts, history)
	}
	if err := f.s.UndoMemory(b.ID, history[0].ID, 4); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, ""); !slices.Equal(got, []string{"Indent with tabs"}) {
		t.Fatalf("after undo recalls %q", got)
	}
}

// A lesson the bot already keeps is refused, so it is never kept twice.
func TestALessonTheBotAlreadyKeepsIsRefused(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev"})
	f.remember(t, b.ID, "Run lint before pushing", 1)
	if _, _, err := f.s.SuggestMemory(b.ID, MemoryDraft{Text: "run lint before pushing", Quote: "always run lint"}, 2); !errors.Is(err, ErrRemembered) {
		t.Fatalf("suggest a kept fact = %v", err)
	}
}

// Only words asking for an exception make a one-off, not the same letters inside other words.
func TestOneOffIsAboutWordsAskingForAnException(t *testing.T) {
	for quote, want := range map[string]bool{
		"Skip it just this once":             true,
		"Leave the flag on for now":          true,
		"This time use staging":              true,
		"a one-off fix":                      true,
		"never tell someone off for a typo":  false,
		"always run lint before every push":  false,
		"Each time you fix a bug, add tests": false,
	} {
		if got := OneOff(quote); got != want {
			t.Errorf("OneOff(%q) = %v", quote, got)
		}
	}
}

// A worker's Project is the registered project at its path, none for an unregistered path; a Home run's is its bot's.
func TestARunsProjectIsTheRegisteredProjectAtItsPathOrItsBotsForAHomeRun(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "UI", Projects: []string{"p2", "p1"}})
	for _, c := range []struct {
		run  Run
		want string
	}{
		{Run{BotID: b.ID, Kind: KindWorker, Project: "/p"}, "p1"},
		{Run{BotID: b.ID, Kind: KindWorker, Project: "p1"}, "p1"},
		{Run{BotID: b.ID, Kind: KindWorker, Project: "/elsewhere"}, ""},
		{Run{BotID: b.ID, Kind: KindChat, Project: f.s.Dir(b.ID)}, "p2"},
	} {
		if got := f.s.ProjectOf(c.run); got != c.want {
			t.Errorf("ProjectOf(%s %s) = %q, want %q", c.run.Kind, c.run.Project, got, c.want)
		}
	}
}

// A lesson that replaces a fact keeps that fact's Project when it names none, and is refused once the fact changed.
func TestAReplacingLessonKeepsTheFactsProjectAndIsRefusedOnceTheFactChanged(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Dev", Projects: []string{"p1"}})
	old := f.rememberIn(t, b.ID, "p1", "Indent with tabs", 1)
	d := f.suggest(t, b.ID, MemoryDraft{Text: "Indent with two spaces", Quote: "always indent with two spaces", Replaces: old.ID}, 2)
	if _, err := f.s.AcceptDraft(d.ID, nil, 3); err != nil {
		t.Fatal(err)
	}
	if got := f.recall(t, b.ID, "p1"); !slices.Equal(got, []string{"Indent with two spaces"}) {
		t.Fatalf("p1 recalls %q", got)
	}
	stale := f.suggest(t, b.ID, MemoryDraft{Text: "Indent with four spaces", Quote: "always indent with four spaces", Replaces: old.ID}, 4)
	if err := f.s.SetFact(b.ID, old.ID, FactSet{Text: "Indent with three spaces"}, 5); err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.AcceptDraft(stale.ID, nil, 6); !errors.Is(err, ErrFactChanged) {
		t.Fatalf("accept a stale lesson = %v", err)
	}
}
