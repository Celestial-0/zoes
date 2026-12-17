package botstore

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func (f *fixture) memoryFile(t *testing.T, id string) string {
	t.Helper()
	b, err := os.ReadFile(filepath.Join(f.s.Dir(id), "MEMORY.md"))
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

func (f *fixture) remember(t *testing.T, id, text string, now int64) Fact {
	t.Helper()
	fact, _, err := f.s.Remember(id, text, SourceChat, "home chat", now)
	if err != nil {
		t.Fatal(err)
	}
	return fact
}

func (f *fixture) history(t *testing.T, id string) []MemoryEntry {
	t.Helper()
	_, h, err := f.s.Memory(id)
	if err != nil {
		t.Fatal(err)
	}
	return h
}

// A remembered fact starts New and lands in MEMORY.md; the same text again, in any case, adds none.
func TestARememberedFactIsNewAndInMemoryMdAndTheSameTextAgainAddsNone(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	fact, added, err := f.s.Remember(b.ID, "  login.spec.ts is flaky  ", SourceRun, "run Dec 1 9:00", 10)
	if err != nil || !added || fact.State != FactNew || fact.Text != "login.spec.ts is flaky" {
		t.Fatalf("remember = %+v, %v, %v", fact, added, err)
	}
	again, added, err := f.s.Remember(b.ID, "LOGIN.SPEC.TS IS FLAKY", SourceChat, "home chat", 11)
	if err != nil || added || again.ID != fact.ID {
		t.Fatalf("again = %+v, %v, %v", again, added, err)
	}
	facts, history, err := f.s.Memory(b.ID)
	if err != nil || len(facts) != 1 || facts[0].SourceLabel != "run Dec 1 9:00" || len(history) != 1 || history[0].Change != ChangeAdded {
		t.Fatalf("memory = %+v, %+v, %v", facts, history, err)
	}
	if got := f.memoryFile(t, b.ID); got != "- login.spec.ts is flaky\n" {
		t.Fatalf("MEMORY.md = %q", got)
	}
}

// A fact is one line of at most 300 characters.
func TestAFactIsOneShortLine(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	for _, text := range []string{"", "two\nlines", strings.Repeat("é", MaxFact+1)} {
		if _, _, err := f.s.Remember(b.ID, text, SourceChat, "", 1); !errors.Is(err, ErrBadFact) {
			t.Errorf("remember %q = %v", text, err)
		}
	}
	if _, _, err := f.s.Remember(b.ID, strings.Repeat("é", MaxFact), SourceChat, "", 1); err != nil {
		t.Fatalf("300 characters = %v", err)
	}
}

// An archived fact leaves MEMORY.md, and only the latest change to each fact can be undone.
func TestArchivingTakesAFactOutOfMemoryMdAndOnlyTheLatestChangeIsUndoable(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	flaky := f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	f.remember(t, b.ID, "Never merge without asking", 2)
	if err := f.s.SetFact(b.ID, flaky.ID, FactSet{State: FactArchived}, 3); err != nil {
		t.Fatal(err)
	}
	if got := f.memoryFile(t, b.ID); got != "- Never merge without asking\n" {
		t.Fatalf("MEMORY.md = %q", got)
	}
	h := f.history(t, b.ID)
	if len(h) != 3 || h[0].Change != ChangeArchived || !h[0].Undoable || !h[1].Undoable || h[2].Undoable {
		t.Fatalf("history = %+v", h)
	}
	if err := f.s.UndoMemory(b.ID, h[2].ID, 4); !errors.Is(err, ErrNotLatest) {
		t.Fatalf("undo of an earlier change = %v", err)
	}
}

// Undo puts a fact back as it was before its latest change, and the change before that becomes the latest.
func TestUndoPutsTheFactBackAndTheChangeBeforeBecomesTheLatest(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	fact := f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	if err := f.s.SetFact(b.ID, fact.ID, FactSet{Text: "login.spec.ts is flaky: 1 run in 6"}, 2); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, fact.ID, FactSet{Forget: true}, 3); err != nil {
		t.Fatal(err)
	}
	if facts, _, _ := f.s.Memory(b.ID); len(facts) != 0 || f.memoryFile(t, b.ID) != "" {
		t.Fatalf("forgotten: facts %+v, MEMORY.md %q", facts, f.memoryFile(t, b.ID))
	}
	h := f.history(t, b.ID)
	if h[0].Change != ChangeForgotten || h[0].Text != "login.spec.ts is flaky: 1 run in 6" {
		t.Fatalf("history = %+v", h)
	}
	if err := f.s.UndoMemory(b.ID, h[0].ID, 4); err != nil {
		t.Fatal(err)
	}
	if got := f.memoryFile(t, b.ID); got != "- login.spec.ts is flaky: 1 run in 6\n" {
		t.Fatalf("after undoing the forget, MEMORY.md = %q", got)
	}
	h = f.history(t, b.ID)
	if len(h) != 2 || h[0].Change != ChangeEdited || !h[0].Undoable {
		t.Fatalf("history = %+v", h)
	}
	if err := f.s.UndoMemory(b.ID, h[0].ID, 5); err != nil {
		t.Fatal(err)
	}
	if facts, _, _ := f.s.Memory(b.ID); len(facts) != 1 || facts[0] != fact {
		t.Fatalf("after undoing the edit = %+v, want %+v", facts, fact)
	}
	if err := f.s.UndoMemory(b.ID, f.history(t, b.ID)[0].ID, 6); err != nil {
		t.Fatal(err)
	}
	if facts, h, _ := f.s.Memory(b.ID); len(facts) != 0 || len(h) != 0 || f.memoryFile(t, b.ID) != "" {
		t.Fatalf("after undoing the add: facts %+v, history %+v", facts, h)
	}
}

// Keeping a kept fact changes nothing and records nothing.
func TestKeepingAKeptFactRecordsNothing(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	fact := f.remember(t, b.ID, "Never merge without asking", 1)
	for range 2 {
		if err := f.s.SetFact(b.ID, fact.ID, FactSet{State: FactKept}, 2); err != nil {
			t.Fatal(err)
		}
	}
	if h := f.history(t, b.ID); len(h) != 2 {
		t.Fatalf("history = %+v", h)
	}
}

// A fact, a change or a bot that isn't there is refused by name.
func TestMemoryRefusesAnUnknownBotFactOrChange(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	if _, _, err := f.s.Memory("bot_gone"); !errors.Is(err, ErrUnknown) {
		t.Errorf("unknown bot = %v", err)
	}
	if err := f.s.SetFact(b.ID, "mem_gone", FactSet{State: FactKept}, 1); !errors.Is(err, ErrUnknownFact) {
		t.Errorf("unknown fact = %v", err)
	}
	if err := f.s.UndoMemory(b.ID, "mch_gone", 1); !errors.Is(err, ErrUnknownEntry) {
		t.Errorf("unknown change = %v", err)
	}
}

// The MEMORY.md a bot wrote before pocketd kept its memory becomes Kept facts on its first change, so none of it is lost.
func TestABotsFirstChangeKeepsTheMemoryMdItWroteItself(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	if err := os.WriteFile(filepath.Join(f.s.Dir(b.ID), "MEMORY.md"), []byte("- Times in Vietnam time\n\nThe repo is acme/web\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	if got := f.memoryFile(t, b.ID); got != "- Times in Vietnam time\n- The repo is acme/web\n- login.spec.ts is flaky\n" {
		t.Fatalf("MEMORY.md = %q", got)
	}
	facts, _, _ := f.s.Memory(b.ID)
	if len(facts) != 3 || facts[2].State != FactKept || facts[2].Text != "Times in Vietnam time" {
		t.Fatalf("facts = %+v", facts)
	}
}

// The Memory tab shows the notes a bot wrote itself before it remembered anything through pocketd.
func TestABotsFirstMemoryReadShowsTheMemoryMdItWroteItself(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	if err := os.WriteFile(filepath.Join(f.s.Dir(b.ID), "MEMORY.md"), []byte("- Times in Vietnam time\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	facts, _, err := f.s.Memory(b.ID)
	if err != nil || len(facts) != 1 || facts[0].State != FactKept || facts[0].Text != "Times in Vietnam time" {
		t.Fatalf("facts = %+v, err %v", facts, err)
	}
}

// A change whose MEMORY.md write failed is committed; making it again writes the file, so the bot never reads a fact
// the owner archived.
func TestRetryingAChangeWhoseFileWriteFailedPutsMemoryMdRight(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	flaky := f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	file := filepath.Join(f.s.Dir(b.ID), "MEMORY.md")
	if err := os.Remove(file); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(file, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, flaky.ID, FactSet{State: FactArchived}, 2); err == nil {
		t.Fatal("archiving wrote MEMORY.md over a folder")
	}
	if err := os.Remove(file); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, flaky.ID, FactSet{State: FactArchived}, 3); err != nil {
		t.Fatal(err)
	}
	if got := f.memoryFile(t, b.ID); got != "" {
		t.Fatalf("MEMORY.md = %q, want the archived fact gone", got)
	}
}

// A forget whose MEMORY.md write failed can't be made again, but retrying it still puts the file right.
func TestRetryingAForgetWhoseFileWriteFailedPutsMemoryMdRight(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	flaky := f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	file := filepath.Join(f.s.Dir(b.ID), "MEMORY.md")
	if err := os.Remove(file); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(file, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, flaky.ID, FactSet{Forget: true}, 2); err == nil {
		t.Fatal("forgetting wrote MEMORY.md over a folder")
	}
	if err := os.Remove(file); err != nil {
		t.Fatal(err)
	}
	if err := f.s.SetFact(b.ID, flaky.ID, FactSet{Forget: true}, 3); !errors.Is(err, ErrUnknownFact) {
		t.Fatalf("forgetting again = %v", err)
	}
	if got := f.memoryFile(t, b.ID); got != "" {
		t.Fatalf("MEMORY.md = %q", got)
	}
}

// MEMORY.md is written from the bot's facts, so a client can read it but not write it.
func TestAClientCantWriteMemoryMd(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	if _, err := f.s.WriteBotFile(b.ID, "MEMORY.md", "- hand edit\n", ""); !errors.Is(err, ErrBadPath) {
		t.Fatalf("writing MEMORY.md = %v", err)
	}
	if _, err := f.s.ReadBotFile(b.ID, "MEMORY.md"); err != nil {
		t.Fatalf("reading MEMORY.md = %v", err)
	}
}

// Undoing a bot's only change when the MEMORY.md write failed doesn't bring the undone fact back as an adopted note.
func TestUndoingTheOnlyChangeWhoseFileWriteFailedAdoptsNothing(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "CI Watch"})
	f.remember(t, b.ID, "login.spec.ts is flaky", 1)
	added := f.history(t, b.ID)[0]
	dir := f.s.Dir(b.ID)
	if err := os.Chmod(dir, 0o500); err != nil {
		t.Fatal(err)
	}
	err := f.s.UndoMemory(b.ID, added.ID, 2)
	if err := os.Chmod(dir, 0o700); err != nil {
		t.Fatal(err)
	}
	if err == nil {
		t.Fatal("undoing wrote MEMORY.md into a read-only folder")
	}
	facts, _, err := f.s.Memory(b.ID)
	if err != nil || len(facts) != 0 {
		t.Fatalf("facts = %+v, err %v", facts, err)
	}
}

func TestEditNotesPreservesFactsAndRejectsStaleOrInvalidBatches(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	original := f.remember(t, b.ID, "First", 10)
	f.remember(t, b.ID, "Second", 11)
	prev := []string{"First", "Second"}
	if err := f.s.EditNotes(b.ID, prev, []string{"Changed", "Second", "Third"}, 20); err != nil {
		t.Fatal(err)
	}
	facts, _, err := f.s.Memory(b.ID)
	if err != nil || len(facts) != 3 || facts[2].ID != original.ID || facts[2].State != FactNew || facts[1].ChangedAt != 11 || facts[0].SourceKind != SourceOwner {
		t.Fatalf("%+v %v", facts, err)
	}
	if err := f.s.EditNotes(b.ID, prev, nil, 21); err == nil {
		t.Fatal("accepted a stale edit")
	}
	prev = []string{"Changed", "Second", "Third"}
	for _, notes := range [][]string{{"one", "ONE"}, {"ok", strings.Repeat("x", MaxFact+1)}} {
		if err := f.s.EditNotes(b.ID, prev, notes, 22); err == nil {
			t.Fatal("accepted invalid lines")
		}
	}
	if got := f.memoryFile(t, b.ID); got != "- Changed\n- Second\n- Third\n" {
		t.Fatal(got)
	}
	if err := f.s.EditNotes(b.ID, prev, []string{"Third"}, 23); err != nil {
		t.Fatal(err)
	}
	if got := f.memoryFile(t, b.ID); got != "- Third\n" {
		t.Fatal(got)
	}
}
