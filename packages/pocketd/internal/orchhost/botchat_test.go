package orchhost

import (
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

func TestAStoppedTurnOfAHomeChatSaysWhoStoppedIt(t *testing.T) {
	f := newBotsFixture(t)
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	e := orch.NewEngine(store, f.h)
	t.Cleanup(e.Close)
	f.h.SetEngine(e)
	if err := store.MarkHome("home", f.pm.ID, 1); err != nil {
		t.Fatal(err)
	}
	for _, id := range []string{"home", "worker"} {
		f.h.Registry.Add(id, "/r", "claude", &promptRecorder{}).Working()
	}
	ends := func(id, by string) (notices []string, stopped *proto.Stopped) {
		a, _ := f.h.Registry.Get(id)
		a.Timeline.Apply(timeline.Event{Kind: "user", Text: "go"}, 1)
		run(t, f.h, id, orch.EffInterrupt, orch.StopPayload{By: by})
		it, _ := a.Timeline.Apply(timeline.Event{Kind: "result", Error: "interrupted"}, 2)
		_, last := a.Timeline.State()
		for seq := int64(1); seq <= last; seq++ {
			if i, ok := a.Timeline.Item(seq); ok && i.Kind == "notice" {
				notices = append(notices, i.Text)
			}
		}
		return notices, it.Stopped
	}
	if notices, s := ends("home", proto.StoppedByOwner); len(notices) != 0 || s == nil || s.By != "owner" {
		t.Fatalf("by the owner: %v, %+v", notices, s)
	}
	if notices, s := ends("home", f.pm.ID); len(notices) != 0 || s == nil || s.By != f.pm.ID {
		t.Fatalf("by the bot itself: %v, %+v", notices, s)
	}
	if notices, s := ends("home", f.qa.ID); len(notices) != 1 || notices[0] != "QA stopped this" || s == nil || s.By != f.qa.ID {
		t.Fatalf("by QA: %v, %+v", notices, s)
	}
	if notices, s := ends("worker", f.qa.ID); len(notices) != 0 || s != nil {
		t.Fatalf("a session that is no Home chat: %v, %+v", notices, s)
	}
}

type interrupted struct {
	promptRecorder
	stops atomic.Int32
}

func (d *interrupted) Interrupt() error { d.stops.Add(1); return nil }

func TestStoppingABotAlsoStopsAPromptWhoseTurnHasntShownAndLeavesAnIdleChatAlone(t *testing.T) {
	f := newBotsFixture(t)
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	e := orch.NewEngine(store, f.h)
	t.Cleanup(e.Close)
	f.h.SetEngine(e)
	if err := store.MarkHome("home", f.pm.ID, 1); err != nil {
		t.Fatal(err)
	}
	e.Live = func(id string) (orch.Session, bool) {
		return orch.Session{ID: id, Agent: "claude", Status: "idle"}, true
	}
	d := &interrupted{}
	a := f.h.Registry.Add("home", "/r", "claude", d)
	a.SetBot(&proto.Bot{ID: f.pm.ID, Name: "PM"})
	if n, err := f.h.StopBot(t.Context(), f.pm.ID); err != nil || n.Turns != 0 || d.stops.Load() != 0 {
		t.Fatalf("idle: %+v, %v, %d interrupts", n, err, d.stops.Load())
	}
	a.Prompted()
	if n, err := f.h.StopBot(t.Context(), f.pm.ID); err != nil || n.Turns != 1 {
		t.Fatalf("starting: %+v, %v", n, err)
	}
	for deadline := time.Now().Add(3 * time.Second); d.stops.Load() == 0 && time.Now().Before(deadline); {
		time.Sleep(5 * time.Millisecond)
	}
	if d.stops.Load() != 1 {
		t.Fatalf("%d interrupts", d.stops.Load())
	}
	for i, want := range []string{"owner", ""} {
		a.Timeline.Apply(timeline.Event{Kind: "user", Text: "go"}, 1)
		it, _ := a.Timeline.Apply(timeline.Event{Kind: "result", Error: "interrupted"}, 2)
		if got := it.Stopped; (got != nil) != (want != "") || got != nil && got.By != want {
			t.Fatalf("turn %d: stopped %+v, want by %q", i, got, want)
		}
	}
}

func TestSwitchKeepsTheConversationOnTheFirstOwnerTurnOnly(t *testing.T) {
	d := &promptRecorder{}
	a, e := promptRig(t, d)
	h := &Host{}
	h.SetEngine(e)
	for i, id := range []string{"unrelated", "previous", "s1"} {
		if err := e.Store().MarkHome(id, "bot_scout", int64(i+1)); err != nil {
			t.Fatal(err)
		}
	}
	if err := e.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO items (session_id, item_id, seq, epoch, kind, body, ts) VALUES
			('unrelated', 'i1', 1, 1, 'user', '{"kind":"user","seq":1,"text":"older chat"}', 1),
			('previous', 'i1', 1, 1, 'user', '{"kind":"user","seq":1,"text":"remember project cedar"}', 2)`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	a.Record(timeline.SwitchNotice("codex", "claude"))
	a.Working()
	for _, text := range []string{"which project?", "thanks"} {
		if _, err := h.prompt(t.Context(), a, orch.TurnPayload{Text: text, Origin: orch.OriginUser}); err != nil {
			t.Fatal(err)
		}
		a.Record(timeline.Event{Kind: "user", Text: d.prompts()[len(d.prompts())-1]})
	}
	got := d.prompts()
	if !strings.Contains(got[0], "remember project cedar") || strings.Contains(got[0], "older chat") || got[1] != "thanks" {
		t.Fatalf("sent %q", got)
	}
	items, _ := a.Timeline.Page(0, 10)
	if len(items) != 3 || items[1].Text != "which project?" {
		t.Fatalf("visible items %+v", items)
	}
}
