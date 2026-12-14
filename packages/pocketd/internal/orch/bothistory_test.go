package orch

import "testing"

func TestLastSaidIsTheBotsLatestMessageAcrossItsHomeChats(t *testing.T) {
	s := openTest(t)
	execAll(t, s,
		`INSERT INTO sessions (id, created_at) VALUES ('h1', 1), ('h2', 2)`,
		`INSERT INTO items (session_id, item_id, seq, epoch, kind, body, ts) VALUES
			('h1', 'i1', 1, 1, 'user', '{"kind":"user","id":"i1","seq":1,"ts":1,"text":"hi"}', 1),
			('h1', 'i2', 2, 1, 'assistant', '{"kind":"assistant","id":"i2","seq":2,"ts":2,"text":"hello"}', 2),
			('h2', 'i1', 1, 1, 'user', '{"kind":"user","id":"i1","seq":1,"ts":3,"text":"again"}', 3)`,
	)
	if agent, seq, err := s.LastSaid("bot_a"); err != nil || agent != "" {
		t.Fatalf("before any Home chat: %q %d, %v", agent, seq, err)
	}
	for i, id := range []string{"h1", "h2"} {
		if err := s.MarkHome(id, "bot_a", int64(i+1)); err != nil {
			t.Fatal(err)
		}
	}
	if agent, seq, err := s.LastSaid("bot_a"); err != nil || agent != "h1" || seq != 2 {
		t.Fatalf("last said = %q %d, %v; want h1 2", agent, seq, err)
	}
}
