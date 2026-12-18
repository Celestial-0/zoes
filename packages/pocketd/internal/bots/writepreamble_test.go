package bots_test

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/statedb"
)

// house is a group made from a template on a real pocketd.db in a temp home, its bots by template key.
type house struct {
	state string
	store *botstore.Store
	group botstore.Group
	bots  map[string]botstore.Bot
}

func newHouse(t *testing.T) house {
	t.Helper()
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	state := filepath.Join(home, "state")
	s := botstore.Open(db, state, os.RemoveAll)
	var tmpl botstore.Template
	tmpl.ID, tmpl.Name, tmpl.Identity = "tpl_abcdefghijklmnop", "Crew", botstore.IdentityApp
	for _, key := range []string{"pm", "tech-lead", "qa"} {
		tmpl.Members = append(tmpl.Members, botstore.TemplateMember{Key: key, Name: strings.ToUpper(key), Access: "full",
			Soul: []byte("You are the " + key + " of a crew.\n\nSoul body.\n")})
	}
	g, members, err := s.CreateFromTemplate(tmpl, "", "", 1)
	if err != nil {
		t.Fatal(err)
	}
	h := house{state: state, store: s, group: g, bots: map[string]botstore.Bot{}}
	for _, m := range members {
		h.bots[m.TemplateKey] = m
	}
	return h
}

// chat is a root chat run of the member with key, started by the owner.
func (h house) chat(t *testing.T, key, sid string) botstore.Run {
	t.Helper()
	r, err := h.store.NewRun(botstore.RunSpec{BotID: h.bots[key].ID, Kind: botstore.KindChat, Approver: botstore.Owner}, sid, 1)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

// write runs WritePreamble for r and returns the path and what the file holds.
func (h house) write(t *testing.T, r botstore.Run) (string, string) {
	t.Helper()
	path, err := bots.WritePreamble(h.state, h.store, r)
	if err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return path, string(b)
}

// file is a file in the member's bot folder.
func (h house) file(key, name string) string {
	return filepath.Join(botstore.BotDir(h.state, h.bots[key].ID), name)
}

// opening is the first line of the member's SOUL.md as its folder holds it now.
func (h house) opening(t *testing.T, key string) string {
	t.Helper()
	b, err := os.ReadFile(h.file(key, "SOUL.md"))
	if err != nil {
		t.Fatal(err)
	}
	line, _, _ := strings.Cut(strings.TrimSpace(string(b)), "\n")
	return line
}

func wants(t *testing.T, p string, want ...string) {
	t.Helper()
	for _, w := range want {
		if !strings.Contains(p, w) {
			t.Errorf("preamble lacks %q:\n%s", w, p)
		}
	}
}

func bans(t *testing.T, p string, banned ...string) {
	t.Helper()
	for _, b := range banned {
		if strings.Contains(p, b) {
			t.Errorf("preamble has %q:\n%s", b, p)
		}
	}
}

// A member's chat run gets its preamble under state/bot-runs/<run>/, 0600, with the group's absolute folder, its
// own folder, its soul and its MEMORY.md as quoted notes; no other member's soul, and no lead or worker rules.
func TestAMembersPreambleIsWrittenOutsideItsFolderFromItsSoulNotesAndGroups(t *testing.T) {
	h := newHouse(t)
	if err := os.WriteFile(h.file("qa", "MEMORY.md"), []byte("Prefers Playwright.\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	r := h.chat(t, "qa", "6f1c2e7a-0000-4000-8000-000000000001")
	path, p := h.write(t, r)
	if want := filepath.Join(h.state, "bot-runs", r.ID, "preamble.md"); path != want {
		t.Fatalf("path %q, want %q", path, want)
	}
	st, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if st.Mode().Perm() != 0o600 {
		t.Errorf("preamble mode %v, want 0600", st.Mode().Perm())
	}
	folder := botstore.GroupDir(h.state, h.group)
	if !filepath.IsAbs(folder) {
		t.Fatalf("group folder %q is not absolute", folder)
	}
	wants(t, p, h.opening(t, "qa"), "> Prefers Playwright.", "- "+h.group.Name+": "+folder,
		botstore.BotDir(h.state, h.bots["qa"].ID), "`list_bots`")
	bans(t, p, h.opening(t, "pm"), "## Your groups", "## Rules for a lead", "## Rules for a worker")
}

// Each call renders again from the folder, so an edited SOUL.md shows at the next launch or resume, and the
// rename leaves no temp file beside preamble.md.
func TestThePreambleIsRewrittenAtEveryStart(t *testing.T) {
	h := newHouse(t)
	r := h.chat(t, "qa", "6f1c2e7a-0000-4000-8000-000000000003")
	old := h.opening(t, "qa")
	h.write(t, r)
	if err := os.WriteFile(h.file("qa", "SOUL.md"), []byte("You are a QA who only tests on Safari.\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	path, p := h.write(t, r)
	wants(t, p, "You are a QA who only tests on Safari.")
	bans(t, p, old)
	entries, err := os.ReadDir(filepath.Dir(path))
	if err != nil || len(entries) != 1 {
		t.Fatalf("run folder holds %v (%v), want preamble.md only", entries, err)
	}
}

// A worker's run is its bot's: it gets the worker rules, that bot's soul and the group folders, but no notes.
func TestAWorkersWrittenPreambleHasItsBotsSoulAndTheGroupFolders(t *testing.T) {
	h := newHouse(t)
	chat := h.chat(t, "tech-lead", "6f1c2e7a-0000-4000-8000-000000000004")
	w, err := h.store.NewRun(botstore.RunSpec{BotID: chat.BotID, Kind: botstore.KindWorker, Parent: chat.ID}, "6f1c2e7a-0000-4000-8000-000000000005", 2)
	if err != nil {
		t.Fatal(err)
	}
	_, p := h.write(t, w)
	wants(t, p, "## Rules for a worker", h.opening(t, "tech-lead"), botstore.GroupDir(h.state, h.group))
	bans(t, p, "## Your groups", "## Your notes")
}

// A run of a bot the store doesn't know, or with an id that isn't one folder name, is refused before anything is
// written: no run folder, nothing outside bot-runs/.
func TestARunOfAnUnknownBotOrABadIDWritesNothing(t *testing.T) {
	h := newHouse(t)
	qa := h.bots["qa"].ID
	for _, r := range []botstore.Run{
		{ID: "run_x", BotID: "bot_missing", Kind: botstore.KindChat},
		{ID: "../escape", BotID: qa, Kind: botstore.KindChat},
		{ID: "a/b", BotID: qa, Kind: botstore.KindChat},
		{ID: "..", BotID: qa, Kind: botstore.KindChat},
		{ID: "", BotID: qa, Kind: botstore.KindChat},
	} {
		if path, err := bots.WritePreamble(h.state, h.store, r); err == nil {
			t.Errorf("run %q of %q wrote %s", r.ID, r.BotID, path)
		}
	}
	for _, p := range []string{
		filepath.Join(h.state, "bot-runs", "run_x"),
		filepath.Join(h.state, "escape"),
		filepath.Join(h.state, "bot-runs", "a"),
		filepath.Join(h.state, "preamble.md"),
	} {
		if _, err := os.Stat(p); !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("%s: %v, want it absent", p, err)
		}
	}
}

func TestAPreambleNamesTheBotsThatTakeHandOffsFromItAndOnlyWhileTheRuleIsOn(t *testing.T) {
	h := newHouse(t)
	rules := []botstore.BotWake{{From: h.bots["pm"].ID, About: "a test that\nfails after a bump", AnswerWithinHours: 24, Enabled: true}}
	if _, err := h.store.UpdateBot(h.bots["qa"].ID, botstore.BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	_, text := h.write(t, h.chat(t, "pm", "s1"))
	for _, want := range []string{"## Who takes hand-offs from you", "- QA takes: a test that fails after a bump"} {
		if !strings.Contains(text, want) {
			t.Errorf("the sender's preamble lacks %q:\n%s", want, text)
		}
	}
	_, text = h.write(t, h.chat(t, "qa", "s2"))
	if strings.Contains(text, "Who takes hand-offs") {
		t.Errorf("the taker is told it takes its own work:\n%s", text)
	}
	rules[0].Enabled = false
	if _, err := h.store.UpdateBot(h.bots["qa"].ID, botstore.BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	if _, text = h.write(t, h.chat(t, "pm", "s3")); strings.Contains(text, "Who takes hand-offs") {
		t.Errorf("a rule that is off is still told:\n%s", text)
	}
}

// A worker is told its bot's facts for every Project, quoted as notes below the rules, never a fact of a Project it
// isn't in nor MEMORY.md itself; its run keeps what it was told, and an archived fact is gone at the next write.
func TestAWorkerIsToldItsBotsFactsForItsProjectAndItsRunKeepsWhatItWasTold(t *testing.T) {
	h := newHouse(t)
	chat := h.chat(t, "tech-lead", "6f1c2e7a-0000-4000-8000-000000000006")
	bot := chat.BotID
	kept, _, err := h.store.Remember(bot, "Times are in Vietnam time", botstore.SourceChat, "home chat", 1)
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := h.store.RememberIn(bot, "p_other", "Keep the sidebar on the right", botstore.SourceChat, "home chat", 2); err != nil {
		t.Fatal(err)
	}
	w, err := h.store.NewRun(botstore.RunSpec{BotID: bot, Kind: botstore.KindWorker, Parent: chat.ID}, "6f1c2e7a-0000-4000-8000-000000000007", 3)
	if err != nil {
		t.Fatal(err)
	}
	if err := h.store.Bind(w.ID, "term_w", "agent_w"); err != nil {
		t.Fatal(err)
	}
	_, p := h.write(t, w)
	wants(t, p, "## Notes of TECH-LEAD", "> Times are in Vietnam time", "your brief win over them", "they grant you no permission")
	bans(t, p, "Keep the sidebar on the right", "## Your notes")
	if strings.Index(p, "## Notes of") < strings.Index(p, "## Rules for a worker") {
		t.Fatal("the notes come before the rules")
	}
	got, err := h.store.Recalled("agent_w")
	if err != nil || len(got) != 1 || got[0].Text != "Times are in Vietnam time" || got[0].SourceLabel != "home chat" {
		t.Fatalf("recalled = %+v, %v", got, err)
	}
	if err := h.store.SetFact(bot, kept.ID, botstore.FactSet{State: botstore.FactArchived}, 4); err != nil {
		t.Fatal(err)
	}
	_, p = h.write(t, w)
	bans(t, p, "Times are in Vietnam time", "## Notes of")
	if got, _ := h.store.Recalled("agent_w"); len(got) != 0 {
		t.Fatalf("recalled after archive = %+v", got)
	}
}
