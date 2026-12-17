package wsserver

import (
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

// wakes records what the server asked the host to queue in a bot's Home chat.
type wakes struct {
	mu   sync.Mutex
	sent []wake
}

type wake struct{ bot, key, text string }

func (w *wakes) wake(bot, key, text string) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.sent = append(w.sent, wake{bot, key, text})
	return nil
}

func (w *wakes) all() []wake {
	w.mu.Lock()
	defer w.mu.Unlock()
	return append([]wake(nil), w.sent...)
}

// handHost is a bots host whose Board holds one To do ticket, and whose wake hook is the returned wakes.
func handHost(t *testing.T) (*botsHost, *board.Store, proto.Ticket, *wakes) {
	t.Helper()
	var tickets *board.Store
	w, folder := &wakes{}, t.TempDir()
	h := newBotsHost(t, func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "board.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(folder, nil); err != nil {
			t.Fatal(err)
		}
		if tickets, err = board.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		s.Board, s.WakeBot = tickets, w.wake
	})
	ticket, err := tickets.Save(proto.Ticket{Title: "Fix login", Prompt: "Users cannot sign in.", Provider: "claude", Folder: folder}, false, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	h.ask("c1", map[string]any{"type": "bot.create", "name": "PM"})
	return h, tickets, ticket, w
}

func TestHandingATicketToABotRecordsItAndWakesTheBotWithTheTicket(t *testing.T) {
	h, _, ticket, w := handHost(t)
	bot := h.bot("PM")
	if m := h.ask("t1", map[string]any{"type": "bot.ticket.hand", "botId": bot.ID, "ticketId": ticket.ID}); m["type"] != "ack" {
		t.Fatalf("hand = %v", m)
	}
	got := w.all()
	if len(got) != 1 || got[0].bot != bot.ID || !strings.Contains(got[0].text, `#1 "Fix login"`) || !strings.Contains(got[0].text, "Users cannot sign in.") {
		t.Fatalf("wakes = %+v", got)
	}
	if handoff, ok, err := h.store.TicketHandoff(ticket.ID); err != nil || !ok || handoff.BotID != bot.ID {
		t.Fatalf("handoff = %+v, %v, %v", handoff, ok, err)
	}
	time.Sleep(2 * time.Millisecond)
	h.ask("t2", map[string]any{"type": "bot.ticket.hand", "botId": bot.ID, "ticketId": ticket.ID})
	if got := w.all(); len(got) != 2 || got[0].key == got[1].key {
		t.Fatalf("a second hand of the same ticket to the same bot sent keys %+v", got)
	}
}

func TestHandingAQueuedTicketTakesItOutOfLineUntilTheBotStartsIt(t *testing.T) {
	h, tickets, ticket, _ := handHost(t)
	if err := tickets.Move(ticket.ID, proto.TicketQueued, "", time.Now()); err != nil {
		t.Fatal(err)
	}
	if m := h.ask("t1", map[string]any{"type": "bot.ticket.hand", "botId": h.bot("PM").ID, "ticketId": ticket.ID}); m["type"] != "ack" {
		t.Fatalf("hand = %v", m)
	}
	if got, _ := tickets.Ticket(ticket.ID); got.State != proto.TicketTodo {
		t.Fatalf("state = %q", got.State)
	}
}

func TestHandingATicketThatCannotBeHandedIsRefusedWithItsCodeAndWakesNoBot(t *testing.T) {
	h, tickets, ticket, w := handHost(t)
	bot := h.bot("PM")
	paused := true
	if _, err := h.store.CreateBot(botstore.Bot{Name: "Asleep"}, []byte("soul"), nil, 2); err != nil {
		t.Fatal(err)
	}
	asleep := h.bot("Asleep")
	if _, err := h.store.UpdateBot(asleep.ID, botstore.BotPatch{Paused: &paused}); err != nil {
		t.Fatal(err)
	}
	live, err := tickets.Save(proto.Ticket{Title: "Running", Prompt: "p", Provider: "claude", Folder: ticket.Folder}, true, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	if err := tickets.Update(live.ID, func(t *proto.Ticket) { t.State = proto.TicketLive }); err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct {
		msg  map[string]any
		code string
	}{
		{map[string]any{"botId": bot.ID, "ticketId": live.ID}, proto.CodeTicketBusy},
		{map[string]any{"botId": bot.ID, "ticketId": "tk_gone"}, proto.CodeUnknownTicket},
		{map[string]any{"botId": "bot_gone", "ticketId": ticket.ID}, proto.CodeUnknownBot},
		{map[string]any{"botId": asleep.ID, "ticketId": ticket.ID}, proto.CodeBotPaused},
	} {
		c.msg["type"] = "bot.ticket.hand"
		if m := h.ask("r", c.msg); m["code"] != c.code {
			t.Errorf("%v = %v, want %s", c.msg, m, c.code)
		}
	}
	if got := w.all(); len(got) != 0 {
		t.Fatalf("wakes = %+v", got)
	}
}

func TestHandingATicketNeedsBotsV2AndAHostThatRunsBots(t *testing.T) {
	h, _, ticket, _ := handHost(t)
	bot := h.bot("PM")
	_, _, plain := local(t, peer.OwnerOf(1), func(s *Server) {
		s.Bots, s.Board, s.WakeBot = h.store, nil, func(string, string, string) error { return nil }
	})
	helloWith(plain)
	plain.send(`{"type":"bot.ticket.hand","id":"n1","botId":"` + bot.ID + `","ticketId":"` + ticket.ID + `"}`)
	if m := plain.recv(); m["type"] != "error" || m["message"] != "Malformed message" {
		t.Fatalf("without bots.v2 = %v", m)
	}
	_, _, noBots := local(t, peer.OwnerOf(1), func(s *Server) { s.Bots = h.store })
	helloWith(noBots, proto.CapBotsV2)
	noBots.send(`{"type":"bot.ticket.hand","id":"n2","botId":"` + bot.ID + `","ticketId":"` + ticket.ID + `"}`)
	for m := noBots.recv(); ; m = noBots.recv() {
		if m["id"] == "n2" {
			if m["type"] != "error" || m["code"] != nil {
				t.Fatalf("on a host that runs no bots = %v", m)
			}
			break
		}
	}
}

func TestTheHandoffTurnNamesTheTicketGivesItsPromptAndPointsAtStartTicket(t *testing.T) {
	got := handoffText(proto.Ticket{Number: 12, Title: "Fix login", Prompt: "Users cannot sign in."})
	for _, want := range []string{`ticket #12 "Fix login"`, "Users cannot sign in.", "start_ticket", "you never change the project yourself"} {
		if !strings.Contains(got, want) {
			t.Errorf("turn %q lacks %q", got, want)
		}
	}
}
