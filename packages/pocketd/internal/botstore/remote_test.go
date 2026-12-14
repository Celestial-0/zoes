package botstore

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"testing"
)

func TestAShippedBotRunsOnTheHostWithItsFolderMemorySkillsAndConnectorsButIsNoBotOfTheHost(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder", Project: "p1"})
	if _, _, err := mac.s.Remember(b.ID, "CI uses Node 18", SourceChat, "home chat", 2); err != nil {
		t.Fatal(err)
	}
	if err := mac.s.SetConnector(b.ID, Connector{Name: "linear", Config: json.RawMessage(`{"type":"http","url":"https://mcp.linear.app","headers":{"Authorization":"{{secret:TOKEN}}"}}`)}); err != nil {
		t.Fatal(err)
	}
	os.MkdirAll(filepath.Join(mac.s.Dir(b.ID), "memory"), 0o700)
	os.WriteFile(filepath.Join(mac.s.Dir(b.ID), "memory", "notes.md"), []byte("deploys on Fridays"), 0o600)
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}

	if err := host.s.Receive(sh, "mac", "p2"); err != nil {
		t.Fatal(err)
	}
	got, err := host.s.Bot(b.ID)
	if err != nil || got.Host != "mac" || got.Project != "p2" || got.Name != "Builder" {
		t.Fatalf("host's copy = %+v, %v", got, err)
	}
	if all, _ := host.s.Bots(); len(all) != 0 {
		t.Fatalf("the host lists %+v as its own", all)
	}
	if _, err := host.s.BotByName("Builder"); err == nil {
		t.Fatal("the host's copy takes hand-offs by name")
	}
	if body, _ := os.ReadFile(filepath.Join(host.s.Dir(b.ID), "memory", "notes.md")); string(body) != "deploys on Fridays" {
		t.Fatalf("notes = %q", body)
	}
	if body, _ := os.ReadFile(filepath.Join(host.s.Dir(b.ID), "MEMORY.md")); string(body) != "- CI uses Node 18\n" {
		t.Fatalf("MEMORY.md = %q", body)
	}
	if cs, _ := host.s.Connectors(b.ID); len(cs) != 1 || cs[0].Name != "linear" {
		t.Fatalf("connectors = %+v", cs)
	}
	if err := host.s.Receive(sh, "mac", "p2"); err != nil {
		t.Fatalf("shipping again: %v", err)
	}
}

func TestShippingABotOnAnotherHarnessMovesTheHostsCopyAndLeavesItsHomeChat(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if err := host.s.SetBotTerminal(b.ID, "t-claude"); err != nil {
		t.Fatal(err)
	}
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if got, _ := host.s.Bot(b.ID); got.Terminal != "t-claude" {
		t.Fatalf("on the same harness its Home chat is %q", got.Terminal)
	}
	sh.Bot.Agent = "codex"
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if got, _ := host.s.Bot(b.ID); got.Agent != "codex" || got.Terminal != "" {
		t.Fatalf("host's copy = %+v", got)
	}
}

func TestTakingBackKeepsWhatTheHostChangedAndLosesNothingItDidNot(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	sent := Revisions(sh.Files)
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	os.WriteFile(filepath.Join(host.s.Dir(b.ID), "memory", "learned.md"), []byte("the API is slow"), 0o600)
	os.Remove(filepath.Join(host.s.Dir(b.ID), "SOUL.md"))
	if _, _, err := host.s.Remember(b.ID, "Tests need Docker", SourceChat, "home chat", 3); err != nil {
		t.Fatal(err)
	}
	// The owner edits the soul here meanwhile; the host never touched it.
	os.WriteFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md"), []byte("edited here"), 0o600)
	back, err := host.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}

	taken, err := mac.s.TakeBack(b.ID, sent, back)
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(taken, []string{"memory/learned.md"}) {
		t.Fatalf("taken = %v", taken)
	}
	if body, _ := os.ReadFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md")); string(body) != "edited here" {
		t.Fatalf("SOUL.md = %q", body)
	}
	facts, _, _ := mac.s.Memory(b.ID)
	if len(facts) != 1 || facts[0].Text != "Tests need Docker" {
		t.Fatalf("facts = %+v", facts)
	}
}

func TestAShipmentNamingAPathOutsideTheFolderIsRefused(t *testing.T) {
	host := newStore(t)
	sh := Shipment{Bot: Bot{ID: "bot_x", Name: "X", Access: "ask", CodeWork: CodeTodo, OpenAtOnce: 1}, Files: map[string][]byte{"../escape": []byte("x")}}
	if err := host.s.Receive(sh, "mac", ""); err == nil {
		t.Fatal("a path out of the folder was written")
	}
	own := Shipment{Bot: Bot{ID: "bot_y", Name: "Y", Access: "ask", CodeWork: CodeTodo, OpenAtOnce: 1}}
	mine, _ := host.s.CreateBot(Bot{Name: "Mine"}, nil, nil, 1)
	own.Bot.ID = mine.ID
	if err := host.s.Receive(own, "mac", ""); err == nil {
		t.Fatal("a shipment overwrote the host's own bot")
	}
}

func TestAFactTheOwnerArchivedWhileTheBotRanElsewhereStaysArchived(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	f, _, err := mac.s.Remember(b.ID, "Node 16 is current", SourceChat, "home chat", 2)
	if err != nil {
		t.Fatal(err)
	}
	sh, _ := mac.s.Ship(b.ID)
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if err := mac.s.SetFact(b.ID, f.ID, FactSet{State: FactArchived}, 3); err != nil {
		t.Fatal(err)
	}
	back, _ := host.s.Ship(b.ID)
	if _, err := mac.s.TakeBack(b.ID, Revisions(sh.Files), back); err != nil {
		t.Fatal(err)
	}
	facts, _, _ := mac.s.Memory(b.ID)
	if len(facts) != 1 || facts[0].State != FactArchived {
		t.Fatalf("facts = %+v", facts)
	}
}

func TestAFirstRunFinishedOnTheHostIsFinishedHere(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b, err := mac.s.CreateBot(Bot{Name: "Builder", FirstRun: true}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	sh, _ := mac.s.Ship(b.ID)
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(host.s.Dir(b.ID), "SOUL.md"), []byte("I build things.\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := host.s.EndFirstRun(b.ID); err != nil {
		t.Fatal(err)
	}
	back, _ := host.s.Ship(b.ID)
	if _, err := mac.s.TakeBack(b.ID, Revisions(sh.Files), back); err != nil {
		t.Fatal(err)
	}
	got, _ := mac.s.Bot(b.ID)
	soul, _ := os.ReadFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md"))
	if got.FirstRun || string(soul) != "I build things.\n" {
		t.Fatalf("bot = %+v, soul %q", got, soul)
	}
}

func TestABotShippedByAnOlderPocketdAsksBeforeNewWork(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	sh.Bot.NewWork = ""
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if got, err := host.s.Bot(b.ID); err != nil || got.NewWork != NewWorkAsk {
		t.Fatalf("host's copy = %+v, %v", got, err)
	}
}

func TestAReshippedBotTakesTheTicketOptInItsOwnerNowHas(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	on := true
	if _, err := mac.s.UpdateBot(b.ID, BotPatch{Tickets: &on}); err != nil {
		t.Fatal(err)
	}
	if sh, err = mac.s.Ship(b.ID); err != nil {
		t.Fatal(err)
	}
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if got, _ := host.s.Bot(b.ID); !got.Tickets {
		t.Fatalf("host's copy = %+v, want tickets on", got)
	}
}

func TestAFolderOverTheShipmentLimitIsRefusedWithoutReadingItWhole(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Builder"})
	big := filepath.Join(f.s.Dir(b.ID), "big.bin")
	if err := os.WriteFile(big, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Truncate(big, 2*MaxShipment); err != nil {
		t.Fatal(err)
	}
	var before, after runtime.MemStats
	runtime.ReadMemStats(&before)
	_, err := f.s.Ship(b.ID)
	runtime.ReadMemStats(&after)
	if err == nil {
		t.Fatal("a folder over the limit was shipped")
	}
	if read := after.TotalAlloc - before.TotalAlloc; read > MaxShipment {
		t.Fatalf("refusing the shipment allocated %d MB", read>>20)
	}
}

func TestTakingBackManyFactsRewritesMemoryOnceAndKeepsEachNewOne(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	for _, text := range []string{"Node 16 is current", "CI runs on Fridays"} {
		if _, _, err := mac.s.Remember(b.ID, text, SourceChat, "home chat", 2); err != nil {
			t.Fatal(err)
		}
	}
	sh, _ := mac.s.Ship(b.ID)
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if _, _, err := host.s.Remember(b.ID, "Deploys need a tag", SourceChat, "home chat", 3); err != nil {
		t.Fatal(err)
	}
	back, _ := host.s.Ship(b.ID)
	heard := 0
	mac.s.Subscribe(func() { heard++ })
	if _, err := mac.s.TakeBack(b.ID, Revisions(sh.Files), back); err != nil {
		t.Fatal(err)
	}
	if facts, _, _ := mac.s.Memory(b.ID); len(facts) != 3 {
		t.Fatalf("facts = %+v, want the new one beside the two it had", facts)
	}
	if heard != 1 {
		t.Fatalf("memory was changed %d times, want once", heard)
	}
}

func TestShippingABotWhoseNotesPredateItsFactsKeepsTheNotesOnTheHost(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	if err := os.WriteFile(filepath.Join(mac.s.Dir(b.ID), "MEMORY.md"), []byte("- Node 16 is current\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	sh, err := mac.s.Ship(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if body, _ := os.ReadFile(filepath.Join(host.s.Dir(b.ID), "MEMORY.md")); string(body) != "- Node 16 is current\n" {
		t.Fatalf("MEMORY.md on the host = %q", body)
	}
}

func TestAShipmentTheHostRefusesLeavesTheCopyItHasAsItWas(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	a, b := mac.bot(t, Bot{Name: "Builder"}), mac.bot(t, Bot{Name: "Scout"})
	for _, id := range []string{a.ID, b.ID} {
		sh, err := mac.s.Ship(id)
		if err != nil {
			t.Fatal(err)
		}
		if err := host.s.Receive(sh, "mac", ""); err != nil {
			t.Fatal(err)
		}
	}
	sh, _ := mac.s.Ship(b.ID)
	sh.Bot.Name = "builder"
	sh.Files["SOUL.md"] = []byte("rewritten")
	sh.Files["memory/new.md"] = []byte("new")
	if err := host.s.Receive(sh, "mac", ""); err == nil {
		t.Fatal("a shipment whose name another copy has was kept")
	}
	if body, _ := os.ReadFile(filepath.Join(host.s.Dir(b.ID), "SOUL.md")); string(body) != "soul of Scout" {
		t.Fatalf("SOUL.md = %q", body)
	}
	if _, err := os.Stat(filepath.Join(host.s.Dir(b.ID), "memory", "new.md")); err == nil {
		t.Fatal("a file of a refused shipment was left")
	}
	if left, _ := filepath.Glob(filepath.Join(host.s.Dir(b.ID), ".*.tmp-*")); len(left) != 0 {
		t.Fatalf("staged files left: %v", left)
	}
}

func TestWhatAHostLastHeldIsKeptAcrossARestart(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Builder"})
	revs := map[string]string{"SOUL.md": Revision([]byte("soul of Builder"))}
	if err := f.s.SetShipped(b.ID, revs); err != nil {
		t.Fatal(err)
	}
	reopened := Open(f.db, f.state, os.RemoveAll)
	if got, err := reopened.Shipped(b.ID); err != nil || !reflect.DeepEqual(got, revs) {
		t.Fatalf("shipped = %v, %v", got, err)
	}
	if err := f.s.SetShipped("bot_gone", revs); !errors.Is(err, ErrUnknown) {
		t.Fatalf("a bot that is gone: %v", err)
	}
}

func TestTakingBackNeverOverwritesAFileTheOwnerChangedWhileTheBotRanElsewhere(t *testing.T) {
	mac, host := newStore(t), newStore(t)
	b := mac.bot(t, Bot{Name: "Builder"})
	sh, _ := mac.s.Ship(b.ID)
	if err := host.s.Receive(sh, "mac", ""); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(host.s.Dir(b.ID), "SOUL.md"), []byte("the host's soul"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md"), []byte("the owner's soul"), 0o600); err != nil {
		t.Fatal(err)
	}
	back, _ := host.s.Ship(b.ID)
	taken, err := mac.s.TakeBack(b.ID, Revisions(sh.Files), back)
	if err != nil || !slices.Equal(taken, []string{"SOUL.md" + ConflictSuffix}) {
		t.Fatalf("taken = %v, %v", taken, err)
	}
	if body, _ := os.ReadFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md")); string(body) != "the owner's soul" {
		t.Fatalf("SOUL.md = %q", body)
	}
	if body, _ := os.ReadFile(filepath.Join(mac.s.Dir(b.ID), "SOUL.md"+ConflictSuffix)); string(body) != "the host's soul" {
		t.Fatalf("the host's version = %q", body)
	}
}
