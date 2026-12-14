package wsserver

import (
	"reflect"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

func TestMarkAsUnreadMovesTheMarkBackToJustBeforeTheBotsLatestMessageAndAPlainReadNeverDoes(t *testing.T) {
	var s *Server
	h := newBotsHost(t, withEngine(t), func(srv *Server) { s = srv })
	b, err := h.store.CreateBot(botstore.Bot{Name: "Scout"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.Orch.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO sessions (id, created_at) VALUES ('h1', 1);
			INSERT INTO items (session_id, item_id, seq, epoch, kind, body, ts) VALUES
			('h1', 'i1', 1, 1, 'user', '{"kind":"user","id":"i1","seq":1,"ts":1,"text":"hi"}', 1),
			('h1', 'i2', 2, 1, 'assistant', '{"kind":"assistant","id":"i2","seq":2,"ts":2,"text":"hello"}', 2)`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if err := s.Orch.Store().MarkHome("h1", b.ID, 1); err != nil {
		t.Fatal(err)
	}
	mark := func(want int64) {
		t.Helper()
		if agent, seq, _ := h.store.ReadMark(b.ID); agent != "h1" || seq != want {
			t.Fatalf("read mark = %s %d, want h1 %d", agent, seq, want)
		}
	}
	for i, msg := range []map[string]any{
		{"type": "bot.read", "botId": b.ID, "agentId": "h1", "seq": 2},
		{"type": "bot.read", "botId": b.ID, "agentId": "h1", "seq": 1},
	} {
		if m := h.ask(string(rune('a'+i)), msg); m["type"] != "ack" {
			t.Fatalf("%v", m)
		}
	}
	mark(2)
	if m := h.ask("u", map[string]any{"type": "bot.read", "botId": b.ID, "agentId": "h1", "seq": 2, "unread": true}); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	mark(1)
}

func TestAnUpdateSetsTheProjectsByPathAndTheFirstLeads(t *testing.T) {
	h := newBotsHost(t)
	b, err := h.store.CreateBot(botstore.Bot{Name: "Scout"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	if m := h.ask("u", map[string]any{"type": "bot.update", "botId": b.ID, "patch": map[string]any{"projects": []string{h.project}, "newWork": "now"}}); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	got := h.bot("Scout")
	if got.Project == "" || !reflect.DeepEqual(got.Projects, []string{got.Project}) || got.NewWork != botstore.NewWorkNow {
		t.Fatalf("bot = %+v", got)
	}
	if m := h.ask("x", map[string]any{"type": "bot.update", "botId": b.ID, "patch": map[string]any{"projects": []string{"/nowhere"}}}); m["type"] != "error" {
		t.Fatalf("an unlisted project was taken: %v", m)
	}
}
