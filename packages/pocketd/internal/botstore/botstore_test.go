package botstore

import (
	"database/sql"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/statedb/dbtest"
)

type fixture struct {
	s       *Store
	db      *sql.DB
	state   string
	trashed []string
}

// newStore is a store over a migrated pocketd.db with projects p1 and p2, trashing by removing.
func newStore(t *testing.T) *fixture {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	if _, err := db.Exec(`INSERT INTO projects (id, path, position) VALUES ('p1', '/p', 0), ('p2', '/q', 1)`); err != nil {
		t.Fatal(err)
	}
	f := &fixture{db: db, state: t.TempDir()}
	f.s = Open(db, f.state, func(path string) error {
		f.trashed = append(f.trashed, path)
		return os.RemoveAll(path)
	})
	return f
}

func (f *fixture) bot(t *testing.T, b Bot) Bot {
	t.Helper()
	b, err := f.s.CreateBot(b, []byte("soul of "+b.Name), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func (f *fixture) group(t *testing.T, g Group, members ...Bot) Group {
	t.Helper()
	var ids []string
	for _, b := range members {
		ids = append(ids, b.ID)
	}
	g, err := f.s.CreateGroup(g, ids, 2)
	if err != nil {
		t.Fatal(err)
	}
	return g
}

func names(bs []Bot) []string {
	var out []string
	for _, b := range bs {
		out = append(out, b.Name)
	}
	return out
}

// A bot is saved with every field and its folder, and reads back as it was made.
func TestABotIsSavedWithItsFolderAndReadsBackAsMade(t *testing.T) {
	f := newStore(t)
	b, err := f.s.CreateBot(Bot{Name: "Reviewer", Project: "p1", Model: "sonnet", Effort: "high", Tools: []string{"Read", "Grep"},
		DisallowedTools: []string{"Bash(git push *)"}, Access: "full", GitHubIdentity: "owner", Askers: []string{"owner"}, FirstRun: true},
		[]byte("I review."), map[string][]byte{"review/SKILL.md": []byte("# Review")}, 7)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(b.ID, "bot_") || len(b.ID) != 20 || b.CreatedAt != 7 || b.Position != 0 {
		t.Fatalf("%+v", b)
	}
	if got, err := f.s.Bot(b.ID); err != nil || !reflect.DeepEqual(got, b) {
		t.Fatalf("%+v %v\nwant %+v", got, err, b)
	}
	if soul, _ := os.ReadFile(filepath.Join(BotDir(f.state, b.ID), "SOUL.md")); string(soul) != "I review." {
		t.Fatalf("%q", soul)
	}
	if skill, _ := os.ReadFile(filepath.Join(SkillsDir(f.state, b.ID), "review", "SKILL.md")); string(skill) != "# Review" {
		t.Fatalf("%q", skill)
	}
}

// A new bot runs at auto; no model and no tool list read back as the host default and every tool,
// while an empty tool list stays empty: no tool at all.
func TestANewBotRunsAtAutoAndItsUnsetModelAndToolsReadAsDefaults(t *testing.T) {
	f := newStore(t)
	a := f.bot(t, Bot{Name: "Ann"})
	if a.Access != "auto" || a.Model != "" || a.Tools != nil {
		t.Fatalf("%+v", a)
	}
	none := f.bot(t, Bot{Name: "Mute", Tools: []string{}})
	if got, _ := f.s.Bot(none.ID); got.Tools == nil || len(got.Tools) != 0 || got.Position != 1 {
		t.Fatalf("%#v", got.Tools)
	}
	if _, err := f.s.CreateBot(Bot{Name: "Root", Access: "settings"}, nil, nil, 1); err == nil {
		t.Fatal("a bot took the agent's own settings as its access")
	}
	if _, err := f.s.Bot("bot_nope"); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
}

// Names are unique per host ignoring case; UniqueName counts up from the base.
func TestABotNameIsUniqueIgnoringCaseAndUniqueNameCountsUp(t *testing.T) {
	f := newStore(t)
	pm := f.bot(t, Bot{Name: "PM"})
	if _, err := f.s.CreateBot(Bot{Name: "pm"}, nil, nil, 1); !errors.Is(err, ErrNameTaken) {
		t.Fatal(err)
	}
	if got := f.s.UniqueName("PM"); got != "PM 2" {
		t.Fatal(got)
	}
	f.bot(t, Bot{Name: "PM 2"})
	if got := f.s.UniqueName("pm"); got != "pm 3" {
		t.Fatal(got)
	}
	if got, err := f.s.BotByName(" pM "); err != nil || got.ID != pm.ID {
		t.Fatalf("%+v %v", got, err)
	}
}

// A group keeps its members in order, the App identity by default, and a folder with NOTES.md.
func TestAGroupKeepsItsMembersInOrder(t *testing.T) {
	f := newStore(t)
	a, b, c := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"}), f.bot(t, Bot{Name: "C"})
	g := f.group(t, Group{Name: "House", Project: "p1"}, c, a, b)
	if !strings.HasPrefix(g.ID, "grp_") || g.Folder != "groups/"+g.ID || g.GitHubIdentity != "app" {
		t.Fatalf("%+v", g)
	}
	if got, err := f.s.Group(g.ID); err != nil || !reflect.DeepEqual(got, g) {
		t.Fatalf("%+v %v", got, err)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"C", "A", "B"}) {
		t.Fatal(names(ms))
	}
	if _, err := os.Stat(filepath.Join(GroupDir(f.state, g), "NOTES.md")); err != nil {
		t.Fatal(err)
	}
	h := f.group(t, Group{Name: "Side", GitHubIdentity: "owner"}, a)
	if in, _ := f.s.GroupsOf(a.ID); len(in) != 1 || in[0].ID != h.ID || in[0].Project != "" {
		t.Fatalf("%+v", in)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"C", "B"}) {
		t.Fatal(names(ms))
	}
}

// A bot is found by its name or its template key, only among bots that share a group with the caller.
func TestFindResolvesANameOrAKeyOnlyAmongBotsThatShareAGroup(t *testing.T) {
	f := newStore(t)
	pm := f.bot(t, Bot{Name: "PM", TemplateKey: "pm"})
	tl := f.bot(t, Bot{Name: "Tech Lead", TemplateKey: "tech-lead"})
	out := f.bot(t, Bot{Name: "Outsider"})
	g := f.group(t, Group{Name: "House"}, pm, tl)
	for _, name := range []string{"Tech Lead", "tech lead", "tech-lead"} {
		if got, err := f.s.Find(pm.ID, name); err != nil || got.ID != tl.ID {
			t.Errorf("%q: %+v %v", name, got, err)
		}
	}
	if _, err := f.s.Find(pm.ID, "Outsider"); !errors.Is(err, ErrNotMember) {
		t.Fatal(err)
	}
	if _, err := f.s.Find(out.ID, "PM"); !errors.Is(err, ErrNotMember) {
		t.Fatal(err)
	}
	if id, ok, err := f.s.Shares(pm.ID, tl.ID); err != nil || !ok || id != g.ID {
		t.Fatalf("%q %v %v", id, ok, err)
	}
	if _, ok, err := f.s.Shares(pm.ID, out.ID); err != nil || ok {
		t.Fatal(ok, err)
	}
}

// Deleting a group trashes its folder and keeps every member as a bot, for a group made from a template too.
func TestDeletingAGroupMadeFromATemplateKeepsItsBots(t *testing.T) {
	f := newStore(t)
	x, y := f.bot(t, Bot{Name: "X", Template: "t"}), f.bot(t, Bot{Name: "Y"})
	g := f.group(t, Group{Name: "G", Template: "t"}, x, y)
	if err := f.s.DeleteGroup(g.ID); err != nil {
		t.Fatal(err)
	}
	if left, _ := f.s.Bots(); !reflect.DeepEqual(names(left), []string{"X", "Y"}) {
		t.Fatal(names(left))
	}
	if want := []string{GroupDir(f.state, g)}; !reflect.DeepEqual(f.trashed, want) {
		t.Fatalf("trashed %v, want %v", f.trashed, want)
	}
	if _, err := f.s.Group(g.ID); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
}

// A group whose folder can't be trashed stays, with its bots.
func TestAGroupWhoseFolderCantBeTrashedStays(t *testing.T) {
	f := newStore(t)
	x := f.bot(t, Bot{Name: "X", Template: "t"})
	g := f.group(t, Group{Name: "G", Template: "t"}, x)
	s := Open(f.db, f.state, func(string) error { return errors.New("no Trash") })
	if err := s.DeleteGroup(g.ID); err == nil {
		t.Fatal("deleted")
	}
	if _, err := s.Group(g.ID); err != nil {
		t.Fatal("the group went")
	}
	if _, err := s.Bot(x.ID); err != nil {
		t.Fatal("the bot went")
	}
}

// Deleting a bot trashes its folder and takes it out of its group.
func TestDeletingABotTakesItOutOfItsGroup(t *testing.T) {
	f := newStore(t)
	a, b := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"})
	g := f.group(t, Group{Name: "G"}, a, b)
	if err := f.s.DeleteBot(a.ID); err != nil {
		t.Fatal(err)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"B"}) {
		t.Fatal(names(ms))
	}
	if !slices.Contains(f.trashed, BotDir(f.state, a.ID)) {
		t.Fatal(f.trashed)
	}
}

// Subscribers hear each committed change and may read the store back from the callback.
func TestSubscribersHearEachChangeAndMayReadTheStoreBack(t *testing.T) {
	f := newStore(t)
	var seen []int
	cancel := f.s.Subscribe(func() {
		bs, err := f.s.Bots()
		if err != nil {
			t.Error(err)
		}
		seen = append(seen, len(bs))
	})
	f.bot(t, Bot{Name: "A"})
	f.bot(t, Bot{Name: "B"})
	f.s.CreateBot(Bot{Name: "a"}, nil, nil, 1) // refused: no change, no call
	cancel()
	f.bot(t, Bot{Name: "C"})
	if !reflect.DeepEqual(seen, []int{1, 2}) {
		t.Fatal(seen)
	}
}

// A read-only store, as the guard opens, reads but never writes.
func TestAReadOnlyStoreReadsButRefusesWrites(t *testing.T) {
	f := newStore(t)
	a := f.bot(t, Bot{Name: "A"})
	ro := OpenReadOnly(f.db, f.state)
	if _, err := ro.Bot(a.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := ro.CreateBot(Bot{Name: "B"}, nil, nil, 1); err == nil {
		t.Fatal("wrote")
	}
	if err := ro.SetBotTerminal(a.ID, "t1"); err == nil {
		t.Fatal("wrote")
	}
}
