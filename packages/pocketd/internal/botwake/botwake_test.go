package botwake

import (
	"context"
	"errors"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/statedb"
)

func ticket(id, filer, state, status, why string) proto.Ticket {
	return proto.Ticket{ID: id, Number: 42, Title: "Fix flaky login test", FiledBy: filer, State: state, Status: status, ClosedWhy: why}
}

func bot(id string, quiet ...string) botstore.Bot {
	return botstore.Bot{ID: id, Name: id, QuietTicketChanges: quiet}
}

func TestATicketWakesItsBotOnceForEachChangeItBecomes(t *testing.T) {
	bots := map[string]botstore.Bot{"ci": bot("ci")}
	merged := ticket("t1", "ci", proto.TicketClosed, "", proto.ClosedMerged)
	due := Dues([]proto.Ticket{merged}, map[string]string{}, bots)
	if len(due) != 1 || due[0].Change != botstore.WakeMerged || !due[0].Wake {
		t.Fatalf("due = %+v, want one merged wake", due)
	}
	if again := Dues([]proto.Ticket{merged}, map[string]string{"t1": due[0].Mark}, bots); len(again) != 0 {
		t.Fatalf("told already, due = %+v", again)
	}
	failed := ticket("t1", "ci", proto.TicketLive, proto.TicketFailed, "")
	if due := Dues([]proto.Ticket{failed}, map[string]string{"t1": Mark(merged)}, bots); len(due) != 1 || due[0].Change != botstore.WakeFailed {
		t.Fatalf("a new change, due = %+v", due)
	}
}

func TestOnlyChangesABotFiledAndWakesForWakeIt(t *testing.T) {
	bots := map[string]botstore.Bot{"ci": bot("ci", botstore.WakeClosed), "paused": {ID: "paused", Paused: true}}
	tickets := []proto.Ticket{
		ticket("mine", "", proto.TicketClosed, "", proto.ClosedMerged),
		ticket("working", "ci", proto.TicketLive, proto.TicketWorking, ""),
		ticket("deleted", "ci", proto.TicketClosed, "", proto.ClosedDeleted),
		ticket("gone", "bot_gone", proto.TicketClosed, "", proto.ClosedMerged),
		ticket("paused", "paused", proto.TicketClosed, "", proto.ClosedMerged),
		ticket("closed", "ci", proto.TicketClosed, "", proto.ClosedByUser),
	}
	due := Dues(tickets, map[string]string{}, bots)
	if len(due) != 1 || due[0].Ticket.ID != "closed" || due[0].Wake {
		t.Fatalf("due = %+v, want only closed, told without a wake", due)
	}
}

func TestAFailedTicketTellsTheBotWhy(t *testing.T) {
	tk := ticket("t1", "ci", proto.TicketLive, proto.TicketFailed, "")
	tk.Why = "pnpm test exited 1"
	got := Text(Due{Ticket: tk, Change: botstore.WakeFailed})
	if !strings.Contains(got, `#42 "Fix flaky login test"`) || !strings.Contains(got, "failed") || !strings.Contains(got, "pnpm test exited 1") {
		t.Fatalf("text = %q", got)
	}
}

// Its bot may have been paused, or the watcher may have missed the retry in between: the new run tells them apart.
func TestATicketThatFailsAgainAfterARetryWakesItsBotAgain(t *testing.T) {
	bots := map[string]botstore.Bot{"ci": bot("ci")}
	first := ticket("t1", "ci", proto.TicketLive, proto.TicketFailed, "")
	first.AgentID = "run-1"
	again := first
	again.AgentID = "run-2"
	if due := Dues([]proto.Ticket{first}, map[string]string{"t1": Mark(first)}, bots); len(due) != 0 {
		t.Fatalf("the same failure, due = %+v", due)
	}
	if due := Dues([]proto.Ticket{again}, map[string]string{"t1": Mark(first)}, bots); len(due) != 1 || !due[0].Wake {
		t.Fatalf("a new run's failure, due = %+v", due)
	}
}

type board struct{ tickets []proto.Ticket }

func (b *board) Snapshot() ([]proto.Ticket, int) { return b.tickets, 4 }
func (b *board) Changed() <-chan struct{}        { return nil }

// The watcher wakes a bot once for a change, also across a restart, and keeps a change the bot can't take yet.
func TestTheWatcherWakesABotOnceAndRetriesAWakeThatFailed(t *testing.T) {
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	store := botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil })
	ci, err := store.CreateBot(botstore.Bot{Name: "CI"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	quiet, err := store.CreateBot(botstore.Bot{Name: "Quiet", QuietTicketChanges: []string{botstore.WakeMerged}}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	tickets := &board{[]proto.Ticket{
		ticket("t1", ci.ID, proto.TicketClosed, "", proto.ClosedMerged),
		ticket("t2", quiet.ID, proto.TicketClosed, "", proto.ClosedMerged),
	}}
	var woke, keys []string
	down := true
	wake := func(id, key, _ string) (Sent, error) {
		keys = append(keys, key)
		if down {
			return Sent{}, errors.New("still starting")
		}
		woke = append(woke, id)
		return Sent{}, nil
	}
	(&Watcher{Tickets: tickets, Bots: store, Wake: wake}).once(context.Background())
	if told, _ := store.TicketsTold(); told["t1"] != "" || told["t2"] != Mark(tickets.tickets[1]) {
		t.Fatalf("told = %v; want t1 kept for a retry and t2 recorded quietly", told)
	}
	down = false
	(&Watcher{Tickets: tickets, Bots: store, Wake: wake}).once(context.Background())
	(&Watcher{Tickets: tickets, Bots: store, Wake: wake}).once(context.Background())
	if len(woke) != 1 || woke[0] != ci.ID {
		t.Fatalf("woke = %v, want CI once", woke)
	}
	if len(keys) != 2 || keys[0] != keys[1] {
		t.Fatalf("keys = %v; a retry must send the same key", keys)
	}
}

func TestATicketWakeThatReportsOnlyWhenItFoundSomethingIsToldHowToSayItFoundNothing(t *testing.T) {
	tk := ticket("t1", "ci", proto.TicketClosed, "", proto.ClosedMerged)
	plain := Text(Due{Bot: bot("ci"), Ticket: tk, Change: botstore.WakeMerged})
	only := Text(Due{Bot: botstore.Bot{ID: "ci", TicketOnlyFound: true}, Ticket: tk, Change: botstore.WakeMerged})
	if strings.Contains(plain, "Quiet:") || !strings.HasPrefix(only, plain) || !strings.Contains(only, "Quiet:") {
		t.Fatalf("plain %q, only when found %q", plain, only)
	}
}
