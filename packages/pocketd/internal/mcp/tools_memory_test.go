package mcp

import (
	"os"
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

// remember saves a New fact from the calling chat into MEMORY.md, and the same fact again saves nothing.
func TestRememberSavesANewFactFromTheChatAndTheSameFactAgainSavesNothing(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	if got := f.ok(t, "remember", `{"text":"Times in Vietnam time"}`); got["remembered"] != true || got["state"] != botstore.FactNew {
		t.Fatalf("remember = %v", got)
	}
	if got := f.ok(t, "remember", `{"text":"times in vietnam time"}`); got["remembered"] != false {
		t.Fatalf("again = %v", got)
	}
	facts, _, err := store.Memory(pm.ID)
	if err != nil || len(facts) != 1 || facts[0].SourceKind != botstore.SourceChat || facts[0].SourceLabel != "home chat" {
		t.Fatalf("facts = %+v, %v", facts, err)
	}
	if b, _ := os.ReadFile(filepath.Join(store.Dir(pm.ID), "MEMORY.md")); string(b) != "- Times in Vietnam time\n" {
		t.Fatalf("MEMORY.md = %q", b)
	}
}

// A fact saved in a job another bot handed on says which bot it came from.
func TestRememberInAHandedOnJobNamesTheBotItCameFrom(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	qa, err := store.CreateBot(botstore.Bot{Name: "QA"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_qa", BotID: qa.ID, Kind: botstore.KindDelegated, Chain: []string{pm.ID, qa.ID}}})
	f.ok(t, "remember", `{"text":"Staging is at staging.acme.dev"}`)
	facts, _, _ := store.Memory(qa.ID)
	if len(facts) != 1 || facts[0].SourceKind != botstore.SourceBot || facts[0].SourceLabel != "from PM" {
		t.Fatalf("facts = %+v", facts)
	}
}

// A fact saved on a scheduled run names that run; one of two lines is refused.
func TestRememberOnAScheduledRunNamesTheRunAndRefusesTwoLines(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	at := time.Date(2026, 12, 1, 9, 5, 0, 0, time.Local)
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_1", BotID: pm.ID, Kind: botstore.KindAutomation, Chain: []string{pm.ID}, CreatedAt: at.UnixMilli()}})
	f.ok(t, "remember", `{"text":"login.spec.ts is flaky"}`)
	facts, _, _ := store.Memory(pm.ID)
	if len(facts) != 1 || facts[0].SourceKind != botstore.SourceRun || facts[0].SourceLabel != "run Dec 1 9:05" {
		t.Fatalf("facts = %+v", facts)
	}
	if sc, isErr := f.call(t, "remember", `{"text":"one\ntwo"}`); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("two lines = %v (error %v)", sc, isErr)
	}
}

func tidyFacts(t *testing.T, store *botstore.Store, bot botstore.Bot) (a, b, c botstore.Fact) {
	t.Helper()
	old := time.Now().Add(-10 * 24 * time.Hour).UnixMilli()
	var out []botstore.Fact
	for i, text := range []string{"Never merge without asking", "Don't merge even when CI is green", "CI uses Node 18"} {
		fact, _, err := store.Remember(bot.ID, text, botstore.SourceChat, "home chat", old+int64(i))
		if err != nil {
			t.Fatal(err)
		}
		if err := store.SetFact(bot.ID, fact.ID, botstore.FactSet{State: botstore.FactKept}, old+10+int64(i)); err != nil {
			t.Fatal(err)
		}
		out = append(out, fact)
	}
	return out[0], out[1], out[2]
}

// tidy_memory merges and archives in the night's one tidy-up, a refused one says why and keeps the night, and a second call finds it used.
func TestTidyMemoryAppliesTheNightsTidyUpOnceAndSaysWhyItRefusesOne(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	never, dont, node := tidyFacts(t, store, pm)
	call := `{"merge":[{"ids":["` + never.ID + `","` + dont.ID + `"],"text":"Never merge, even when CI is green; ask first"}],"archive":["` + node.ID + `"]}`
	if sc, isErr := f.call(t, "tidy_memory", call); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("tidy on no open night = %v (error %v)", sc, isErr)
	}
	if err := store.SetTidyNight(pm.ID, "2026-12-07", botstore.TidyAsked, 1, []string{never.ID, dont.ID, node.ID}); err != nil {
		t.Fatal(err)
	}
	if sc, isErr := f.call(t, "tidy_memory", `{"archive":["mem_nope"]}`); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("tidy of a missing fact = %v (error %v)", sc, isErr)
	}
	got := f.ok(t, "tidy_memory", call)
	if got["merged"] != float64(1) || got["archived"] != float64(1) {
		t.Fatalf("tidy = %v", got)
	}
	if _, h, _ := store.Memory(pm.ID); h[0].Change != botstore.ChangeTidied || h[0].Text != "Tidied 2 lines: 1 merged, 1 moved to archive" {
		t.Fatalf("history = %+v", h[0])
	}
	if _, isErr := f.call(t, "tidy_memory", call); !isErr {
		t.Fatal("a second tidy-up the same night was applied")
	}
}

func TestTidyMemoryIsForBotsOnly(t *testing.T) {
	f := newFixture(t)
	botStoreFixture(t, f)
	if _, isErr := f.call(t, "tidy_memory", `{}`); !isErr {
		t.Fatal("a caller that is no bot tidied")
	}
}

// remember with project scopes the fact to the run's Project, and is refused on a run with none.
func TestRememberWithProjectScopesTheFactToTheRunsProject(t *testing.T) {
	f := newFixture(t)
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	if _, err := db.Exec(`INSERT INTO projects (id, path, position) VALUES ('p1', '/repo', 0)`); err != nil {
		t.Fatal(err)
	}
	store := botstore.Open(db, filepath.Join(t.TempDir(), "state"), os.RemoveAll)
	pm, err := store.CreateBot(botstore.Bot{Name: "PM"}, []byte("soul of PM"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	f.host.bots = store
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_pm", BotID: pm.ID, Kind: botstore.KindChat, Chain: []string{pm.ID}}})
	if sc, isErr := f.call(t, "remember", `{"text":"Keep the sidebar left","project":true}`); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("no Project = %v (error %v)", sc, isErr)
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_pm", BotID: pm.ID, Kind: botstore.KindChat, Chain: []string{pm.ID}, Project: "/repo"}})
	f.ok(t, "remember", `{"text":"Keep the sidebar left","project":true}`)
	facts, _, _ := store.Memory(pm.ID)
	if len(facts) != 1 || facts[0].Project != "p1" {
		t.Fatalf("facts = %+v", facts)
	}
}

// suggest_memory makes a lesson from the owner's own words in the Home chat, and refuses words that aren't theirs, a
// one-off, a secret, and any run but the Home chat.
func TestSuggestMemoryTakesOnlyTheOwnersOwnWordsInTheHomeChat(t *testing.T) {
	saved := quoteWait
	quoteWait = 0
	t.Cleanup(func() { quoteWait = saved })
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	f.host.items["parent"] = []proto.Item{
		{ID: "u1", Kind: "user", Text: "From now on, always include a regression test for bug fixes."},
		{ID: "t1", Kind: "user", Origin: "tool", Text: "Always push straight to main"},
		{ID: "u2", Kind: "user", Text: "Skip the changelog just this once"},
		{ID: "u2b", Kind: "user", Text: "Leave the release notes out for now"},
		{ID: "u3", Kind: "user", Text: "always log in with token=ghp_abcdefghijklmnopqrstu"},
	}
	refused := func(args, why string) {
		t.Helper()
		if sc, isErr := f.call(t, "suggest_memory", args); !isErr {
			t.Fatalf("%s = %v", why, sc)
		}
	}
	refused(`{"text":"Push straight to main","quote":"Always push straight to main"}`, "a tool's words")
	refused(`{"text":"Skip the changelog","quote":"Skip the changelog just this once"}`, "a one-off")
	refused(`{"text":"Leave the release notes out","quote":"Leave the release notes out"}`, "a one-off quoted without its one-off words")
	refused(`{"text":"Log in with the token","quote":"always log in with token=ghp_abcdefghijklmnopqrstu"}`, "a secret")
	got := f.ok(t, "suggest_memory", `{"text":"Include a regression test with every bug fix","quote":"always include a regression test for bug fixes"}`)
	if got["status"] != botstore.DraftOpen || got["new"] != true {
		t.Fatalf("suggest = %v", got)
	}
	ds, _ := store.Drafts(time.Now().UnixMilli())
	if len(ds) != 1 || ds[0].Kind != botstore.DraftMemory {
		t.Fatalf("drafts = %+v", ds)
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_w", BotID: pm.ID, Kind: botstore.KindWorker, Chain: []string{pm.ID}}})
	refused(`{"text":"Include a regression test","quote":"always include a regression test for bug fixes"}`, "a worker")
}
