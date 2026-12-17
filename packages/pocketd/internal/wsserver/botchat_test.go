package wsserver

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"sync"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/orchhost"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

// chatting is a bot with Home chat h1 of two items, and session x of no bot.
func chatting(t *testing.T, opts ...func(*Server)) (*botsHost, *Server, botstore.Bot) {
	t.Helper()
	var s *Server
	h := newBotsHost(t, append([]func(*Server){withEngine(t), func(srv *Server) { s = srv }}, opts...)...)
	b, err := h.store.CreateBot(botstore.Bot{Name: "Scout"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.Orch.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO sessions (id, created_at) VALUES ('h1', 1), ('x', 1);
			INSERT INTO items (session_id, item_id, seq, epoch, kind, body, ts) VALUES
			('h1', 'i1', 1, 1, 'user', '{"kind":"user","id":"i1","seq":1,"ts":1,"text":"hi"}', 1),
			('h1', 'i2', 2, 1, 'assistant', '{"kind":"assistant","id":"i2","seq":2,"ts":2,"text":"see https://a.dev"}', 2),
			('x', 'i1', 1, 1, 'user', '{"kind":"user","id":"i1","seq":1,"ts":1,"text":"hi"}', 1)`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if err := s.Orch.Store().MarkHome("h1", b.ID, 1); err != nil {
		t.Fatal(err)
	}
	return h, s, b
}

func TestTheChatVerbsRefuseABotOrItemThatIsntThere(t *testing.T) {
	h, _, b := chatting(t, func(s *Server) {
		s.StopBot = func(_ context.Context, id string) (orchhost.Stopped, error) {
			_, err := s.Bots.Bot(id)
			return orchhost.Stopped{}, err
		}
	})
	for name, m := range map[string]map[string]any{
		"react, no bot":       {"type": "bot.react", "botId": "bot_gone", "agentId": "h1", "itemId": "i2", "emoji": "👍"},
		"react, no item":      {"type": "bot.react", "botId": b.ID, "agentId": "h1", "itemId": "i9", "emoji": "👍"},
		"react, not its chat": {"type": "bot.react", "botId": b.ID, "agentId": "x", "itemId": "i1", "emoji": "👍"},
		"pin, no bot":         {"type": "bot.pin", "botId": "bot_gone", "agentId": "h1", "itemId": "i2", "pinned": true},
		"pin, no item":        {"type": "bot.pin", "botId": b.ID, "agentId": "h1", "itemId": "i9", "pinned": true},
		"library, no bot":     {"type": "bot.library", "botId": "bot_gone", "filter": "all", "order": "newest"},
		"put, no bot":         {"type": "bot.attachment.put", "botId": "bot_gone", "fileId": "f1", "name": "a.txt", "index": 0, "data": "aGk=", "last": true},
		"put, not started":    {"type": "bot.attachment.put", "botId": b.ID, "fileId": "f1", "name": "a.txt", "index": 1, "data": "aGk=", "last": true},
		"stop, no bot":        {"type": "bot.stop", "botId": "bot_gone"},
		"reply, no item":      {"type": "agent.prompt", "agentId": "h1", "text": "why", "replyTo": map[string]any{"agentId": "h1", "itemId": "i9"}},
		"reply, not a bot's":  {"type": "agent.prompt", "agentId": "x", "text": "why", "replyTo": map[string]any{"agentId": "x", "itemId": "i1"}},
		"prompt, no file":     {"type": "agent.prompt", "agentId": "h1", "text": "why", "files": []string{"f9"}},
	} {
		if r := h.ask(name, m); r["type"] != "error" || r["message"] == "" {
			t.Errorf("%s = %v", name, r)
		}
	}
	if marks, _ := h.store.Marks(b.ID); len(marks) != 0 {
		t.Fatalf("marks = %+v", marks)
	}
}

func TestADeviceWithoutTheOwnersScopeSendsNoReplyOrFile(t *testing.T) {
	_, _, p := local(t, peer.Principal{Kind: peer.Device, Scopes: []peer.Scope{peer.Observe, peer.Drive}}, withEngine(t))
	p.hello()
	p.send(`{"type":"agent.prompt","id":"p1","agentId":"a2","text":"hi","files":["f1"]}`)
	for {
		if m := p.recv(); m["id"] == "p1" {
			if m["message"] != "Only the owner replies and sends files in a bot's chat" {
				t.Fatalf("%v", m)
			}
			return
		}
	}
}

func TestAPinShowsInTheLibraryUntilItIsTakenOff(t *testing.T) {
	h, _, b := chatting(t)
	kinds := func(id, filter string) (out []string) {
		raw, _ := json.Marshal(h.ask(id, map[string]any{"type": "bot.library", "botId": b.ID, "filter": filter, "order": "newest"}))
		var l proto.BotLibrary
		json.Unmarshal(raw, &l)
		for _, e := range l.Entries {
			if e.AgentID != "h1" || e.ItemID != "i2" {
				t.Fatalf("entry = %+v", e)
			}
			out = append(out, e.Kind)
		}
		return out
	}
	pin := func(id string, on bool) {
		if r := h.ask(id, map[string]any{"type": "bot.pin", "botId": b.ID, "agentId": "h1", "itemId": "i2", "pinned": on}); r["type"] != "ack" {
			t.Fatalf("pin = %v", r)
		}
	}
	pin("p1", true)
	if got := kinds("l1", "all"); len(got) != 2 || got[0] != "pin" || got[1] != "link" {
		t.Fatalf("all = %v", got)
	}
	if got := kinds("l2", "links"); len(got) != 1 || got[0] != "link" {
		t.Fatalf("links = %v", got)
	}
	pin("p2", false)
	if got := kinds("l3", "all"); len(got) != 1 || got[0] != "link" {
		t.Fatalf("all, unpinned = %v", got)
	}
}

func TestAMarkOnAMessageARewindDroppedComesOffAndNoNewOneGoesOn(t *testing.T) {
	h, s, b := chatting(t)
	on := func(kind string, more map[string]any) map[string]any {
		m := map[string]any{"type": kind, "botId": b.ID, "agentId": "h1", "itemId": "i2"}
		maps.Copy(m, more)
		return m
	}
	pin, unpin, react := map[string]any{"pinned": true}, map[string]any{"pinned": false}, map[string]any{"emoji": "👍"}
	h.ask("1", on("bot.pin", pin))
	h.ask("2", on("bot.react", react))
	if err := s.Orch.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`DELETE FROM items WHERE item_id = 'i2'`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	for i, m := range []map[string]any{on("bot.pin", unpin), on("bot.react", react)} {
		if r := h.ask(fmt.Sprint("off", i), m); r["type"] != "ack" {
			t.Errorf("%v = %v", m, r)
		}
	}
	for i, m := range []map[string]any{on("bot.pin", pin), on("bot.react", react)} {
		if r := h.ask(fmt.Sprint("on", i), m); r["type"] != "error" {
			t.Errorf("%v = %v", m, r)
		}
	}
	if marks, _ := h.store.Marks(b.ID); len(marks) != 0 {
		t.Fatalf("marks = %+v", marks)
	}
}

func TestPinsChangedAtOnceLeaveTheLibraryAndTheMarksAgreeing(t *testing.T) {
	_, s, b := chatting(t)
	for range 40 {
		var wg sync.WaitGroup
		for i := range 6 {
			wg.Go(func() {
				s.mark(proto.ClientMessage{Type: "bot.pin", BotID: b.ID, AgentID: "h1", ItemID: "i2", Pinned: i%2 == 0})
			})
		}
		wg.Wait()
		marks, _ := s.Bots.Marks(b.ID)
		entries, _, _ := s.Orch.Store().Library(orch.LibraryQuery{Bot: b.ID, Filter: proto.LibraryAll, Limit: 9})
		if listed := len(entries) == 2; listed != (len(marks) == 1) {
			t.Fatalf("marks %+v, library %+v", marks, entries)
		}
	}
}

func TestAFileForABotArrivesInChunksAndReadsBack(t *testing.T) {
	h, _, b := chatting(t)
	for i, part := range []string{"all ", "green"} {
		r := h.ask(part, map[string]any{"type": "bot.attachment.put", "botId": b.ID, "fileId": "f1", "name": "../report.txt", "index": i, "data": base64.StdEncoding.EncodeToString([]byte(part)), "last": i == 1})
		if want := []string{"ack", "bot.attachment.done"}[i]; r["type"] != want {
			t.Fatalf("part %d = %v", i, r)
		}
	}
	r := h.ask("read", map[string]any{"type": "bot.attachment", "botId": b.ID, "fileId": "f1"})
	if data, _ := base64.StdEncoding.DecodeString(r["data"].(string)); string(data) != "all green" || r["name"] != "report.txt" {
		t.Fatalf("file = %v", r)
	}
}

func TestStopAllSumsTheBotsAndPassesOneItCantReach(t *testing.T) {
	h, _, b := chatting(t, func(s *Server) {
		s.StopBot = func(_ context.Context, id string) (orchhost.Stopped, error) {
			if bot, _ := s.Bots.Bot(id); bot.Name == "Away" {
				return orchhost.Stopped{}, errors.New("Couldn't reach devbox")
			}
			return orchhost.Stopped{Turns: 1, Workers: 2, Queued: 3}, nil
		}
	})
	for _, name := range []string{"Away", "Echo"} {
		if _, err := h.store.CreateBot(botstore.Bot{Name: name}, nil, nil, 1); err != nil {
			t.Fatal(err)
		}
	}
	if r := h.ask("one", map[string]any{"type": "bot.stop", "botId": b.ID}); r["turns"] != 1.0 || r["workers"] != 2.0 || r["queued"] != 3.0 {
		t.Fatalf("bot.stop = %v", r)
	}
	if r := h.ask("all", map[string]any{"type": "bots.stop"}); r["type"] != "bots.stopped" || r["turns"] != 2.0 || r["workers"] != 4.0 || r["queued"] != 6.0 {
		t.Fatalf("bots.stop = %v", r)
	}
}

func TestABotAtWorkCountsItsTurnsAndSaysWhatItWaitsFor(t *testing.T) {
	ref := &proto.Bot{ID: "bot_a"}
	sessions := []proto.AgentSummary{{ID: "home", Bot: ref, Status: "needsYou"}, {ID: "worker", Bot: ref, Status: "working"}, {ID: "idle", Bot: ref, Status: "idle"}, {ID: "mine", Status: "working"}}
	ask := func(agent, tool string, d proto.ToolDetail) proto.PermissionRequest {
		return proto.PermissionRequest{AgentID: agent, ToolName: tool, Detail: d}
	}
	for _, c := range []struct {
		asks []proto.PermissionRequest
		want string
	}{
		{nil, "Needs you"},
		{[]proto.PermissionRequest{ask("mine", "Bash", proto.ToolDetail{Command: "ls"}), ask("home", "Bash", proto.ToolDetail{Command: "make deploy\nls"})}, "Wants to run make deploy"},
		{[]proto.PermissionRequest{ask("worker", "Edit", proto.ToolDetail{Path: "/w/src/main.go"})}, "Wants to edit main.go"},
		{[]proto.PermissionRequest{ask("home", "AskUserQuestion", proto.ToolDetail{Input: json.RawMessage(`{"questions":[{"question":"Which page first?"}]}`)})}, "Which page first?"},
	} {
		if running, needs := atWork("bot_a", sessions, c.asks); running != 2 || needs != c.want {
			t.Errorf("at work = %d %q, want 2 %q", running, needs, c.want)
		}
	}
}

func TestAPinWhoseMarkCantBeWrittenLeavesTheLibraryAsItWas(t *testing.T) {
	h, _, b := chatting(t)
	if _, err := h.db.Exec(`CREATE TRIGGER no_marks BEFORE INSERT ON bot_marks BEGIN SELECT RAISE(ABORT, 'disk full'); END`); err != nil {
		t.Fatal(err)
	}
	if r := h.ask("p", map[string]any{"type": "bot.pin", "botId": b.ID, "agentId": "h1", "itemId": "i2", "pinned": true}); r["type"] != "error" {
		t.Fatalf("pin = %v", r)
	}
	if r := h.ask("l", map[string]any{"type": "bot.library", "botId": b.ID, "filter": "all", "order": "newest"}); len(r["entries"].([]any)) != 1 {
		t.Fatalf("library = %v", r)
	}
}

func TestAReplySentAgainIsAcceptedAgainOnceWhatItQuotesIsGone(t *testing.T) {
	h, s, b := chatting(t)
	s.Agents.Add("live", "/r", "claude", &fakeDriver{})
	if err := s.Orch.Store().MarkHome("live", b.ID, 2); err != nil {
		t.Fatal(err)
	}
	reply := func(id string) map[string]any {
		return h.ask(id, map[string]any{"type": "agent.prompt", "agentId": "live", "text": "why", "replyTo": map[string]any{"agentId": "h1", "itemId": "i2"}})
	}
	if r := reply("r1"); r["type"] != "ack" {
		t.Fatalf("first = %v", r)
	}
	if err := s.Orch.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`DELETE FROM items WHERE item_id = 'i2'`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if r := reply("r2"); r["type"] != "error" {
		t.Fatalf("a new one = %v", r)
	}
	if r := reply("r1"); r["type"] != "ack" {
		t.Fatalf("again = %v", r)
	}
}
