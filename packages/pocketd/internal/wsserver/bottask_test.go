package wsserver

import (
	"context"
	"encoding/json"
	"slices"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func TestTheWorkerVerbsAnswerWhatCameOfThem(t *testing.T) {
	h, _, b := chatting(t, func(s *Server) {
		find := func(id, task string) error {
			if _, err := s.Bots.Bot(id); err != nil {
				return err
			}
			if task != "t1" {
				return &orch.Failure{Code: orch.CodeNotFound, Message: "This bot has no such work"}
			}
			return nil
		}
		s.StopTask = func(_ context.Context, id, task string) error { return find(id, task) }
		s.Proof = func(_ context.Context, id, task string) (proto.BotProof, error) {
			return proto.BotProof{Problem: "noPR"}, find(id, task)
		}
	})
	for _, c := range []struct{ verb, bot, task, want string }{
		{"bot.worker.stop", b.ID, "t1", "ack"}, {"bot.worker.stop", b.ID, "t9", "error"}, {"bot.worker.stop", "bot_gone", "t1", "error"},
		{"bot.proof", b.ID, "t1", "bot.proof"}, {"bot.proof", b.ID, "t9", "error"},
	} {
		r := h.ask(c.verb+c.bot+c.task, map[string]any{"type": c.verb, "botId": c.bot, "taskId": c.task})
		if r["type"] != c.want || c.want == "bot.proof" && (r["problem"] != "noPR" || r["taskId"] != "t1") {
			t.Errorf("%+v = %v", c, r)
		}
	}
}

// asking has session h1, a run of b, ask to run command; it gives the request's id and its decision.
func asking(t *testing.T, s *Server, b botstore.Bot, command string) (string, chan string) {
	t.Helper()
	if _, err := s.Bots.RunOfAgent("h1"); err != nil {
		run, err := s.Bots.NewRun(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Access: "ask", Approver: botstore.Owner}, "sid", 1)
		if err != nil {
			t.Fatal(err)
		}
		if err := s.Bots.Bind(run.ID, "t-h1", "h1"); err != nil {
			t.Fatal(err)
		}
	}
	decided := make(chan string, 1)
	go func() {
		decided <- s.Broker.AskFor(context.Background(), proto.PermissionRequest{AgentID: "h1", ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: command}}, "", time.Minute).Decision
	}()
	for range 400 {
		if open := s.Broker.Open(); len(open) == 1 {
			return open[0].RequestID, decided
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatal("nothing asked")
	return "", nil
}

func TestAlwaysSavesTheCommandForTheBotThatAskedAndSaysSo(t *testing.T) {
	h, s, b := chatting(t)
	for _, c := range []struct {
		command, option string
		want            []string
	}{{"ls", "", nil}, {"ls *", proto.OptionBotAlways, nil}, {"make", proto.OptionBotAlways, []string{"make"}}} {
		request, decided := asking(t, s, b, c.command)
		h.p.send(`{"type":"permission.resolve","id":"` + c.command + `","requestId":"` + request + `","decision":"allow","option":"` + c.option + `"}`)
		if d := <-decided; d != "allow" {
			t.Fatalf("%s: %s", c.command, d)
		}
		if c.want != nil {
			for m := h.p.recv(); m["type"] != "bot.notice" || m["text"] != "Saved to Scout's settings" || m["botId"] != b.ID; m = h.p.recv() {
				if m["type"] == "error" {
					t.Fatal(m)
				}
			}
		}
		if got, _ := h.store.Bot(b.ID); !slices.Equal(got.Allow, c.want) {
			t.Errorf("%s with %q: allowed %q", c.command, c.option, got.Allow)
		}
	}
}

// An ask of a bot's chat on a linked host has no request in this broker: its answer goes there, and the rule is kept here.
func TestAnAskOfALinkedHostIsFoundByWhatItsMirrorKept(t *testing.T) {
	_, s, b := chatting(t)
	s.AskingBot = func(string) string { return "bot_member" }
	if err := s.Orch.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO sessions (id, created_at) VALUES ('devbox/h', 1)`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if err := s.Orch.Store().MarkHome("devbox/h", b.ID, 1); err != nil {
		t.Fatal(err)
	}
	payload, _ := json.Marshal(orch.PermissionOf(proto.PermissionRequest{ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "make"}}))
	s.Orch.AskOpened("devbox/h", "devbox/r1", "permission", payload)
	c := &conn{s: s}
	if a, ok := c.ask("devbox/r1"); !ok || a != (openAsk{"devbox/h", "bot_member", "make"}) {
		t.Fatalf("%+v, %v", a, ok)
	}
	s.Orch.AskClosed("devbox/h", "devbox/r1", "", nil)
	for _, id := range []string{"devbox/r1", "devbox/r9", "r1"} {
		if a, ok := c.ask(id); ok {
			t.Errorf("%s: %+v", id, a)
		}
	}
}

func TestOnlyTheOwnerSavesACommandForABot(t *testing.T) {
	var s *Server
	_, _, p := local(t, peer.Principal{Kind: peer.Device, Scopes: []peer.Scope{peer.Observe, peer.Drive, peer.Approve}}, withEngine(t), func(srv *Server) { s = srv })
	p.hello()
	go s.Broker.AskFor(t.Context(), proto.PermissionRequest{AgentID: "a1", ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "make"}}, "", time.Minute)
	request := ""
	for m := p.recv(); ; m = p.recv() {
		if r, ok := m["request"].(map[string]any); ok {
			request = r["requestId"].(string)
			break
		}
	}
	p.send(`{"type":"permission.resolve","id":"r","requestId":"` + request + `","decision":"allow","option":"bot-always"}`)
	for m := p.recv(); ; m = p.recv() {
		if m["id"] == "r" {
			if m["message"] != errOwnerSaves.Error() {
				t.Fatalf("%v", m)
			}
			break
		}
	}
	if len(s.Broker.Open()) != 1 {
		t.Fatal("the refused answer closed the ask")
	}
}

func TestAlwaysThatCantBeSavedSaysSoThoughTheCommandRan(t *testing.T) {
	h, s, b := chatting(t)
	if _, err := h.db.Exec(`CREATE TRIGGER no_rules BEFORE INSERT ON bot_allow BEGIN SELECT RAISE(ABORT, 'disk full'); END`); err != nil {
		t.Fatal(err)
	}
	request, decided := asking(t, s, b, "make")
	if r := h.ask("a", map[string]any{"type": "permission.resolve", "requestId": request, "decision": "allow", "option": proto.OptionBotAlways}); r["type"] != "error" || <-decided != "allow" {
		t.Fatalf("%v", r)
	}
}
