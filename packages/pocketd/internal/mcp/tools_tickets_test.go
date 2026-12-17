package mcp

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

// boardFixture gives the fixture's host a Board over one project, which every bot run works in.
func boardFixture(t *testing.T, f *fixture) *board.Store {
	t.Helper()
	repo := filepath.Join(filepath.VolumeName(os.TempDir()), "/repo")
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	tx, err := db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := registry.Insert(tx, registry.State{Projects: []proto.RegistryProject{{ID: "p1", Path: repo}}}); err != nil {
		t.Fatal(err)
	}
	if err := tx.Commit(); err != nil {
		t.Fatal(err)
	}
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	s, err := board.Open(db, reg.Load)
	if err != nil {
		t.Fatal(err)
	}
	f.host.board, f.host.project = s, repo
	return s
}

func setCodeWork(t *testing.T, store *botstore.Store, id, mode string, open int) botstore.Bot {
	t.Helper()
	on := true
	b, err := store.UpdateBot(id, botstore.BotPatch{CodeWork: &mode, OpenAtOnce: &open, Tickets: &on})
	if err != nil {
		t.Fatal(err)
	}
	return b
}

// A bot's ticket lands in the column its owner chose, carries the bot as its filer, and the same title again goes
// on that ticket as a comment.
func TestFileTicketLandsInTheBotsColumnAndTheSameTitleAgainBecomesAComment(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	pm = setCodeWork(t, store, pm.ID, botstore.CodeQueued, 3)
	asBot(f, pm)
	got := f.ok(t, "file_ticket", `{"title":"Fix flaky login test","prompt":"Wait for the session cookie."}`)
	if got["filed"] != true || got["state"] != proto.TicketQueued {
		t.Fatalf("file_ticket = %v", got)
	}
	again := f.ok(t, "file_ticket", `{"title":"fix flaky login test","prompt":"Failed again on run 37."}`)
	if again["filed"] != false || fmt.Sprint(again["number"]) != fmt.Sprint(got["number"]) {
		t.Fatalf("again = %v, want a comment on #%v", again, got["number"])
	}
	all, _ := tickets.Snapshot()
	if len(all) != 1 || all[0].FiledBy != pm.ID || all[0].FiledByName != "PM" {
		t.Fatalf("tickets = %+v", all)
	}
	listed := f.ok(t, "list_my_tickets", `{}`)
	if s := fmt.Sprint(listed["open"]); s != "[map[number:1 state:queued title:Fix flaky login test]]" {
		t.Fatalf("open = %s", s)
	}
}

// A bot files nothing until its owner turns tickets on for it.
func TestFileTicketIsRefusedWhileTicketsAreOff(t *testing.T) {
	f := newFixture(t)
	_, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	asBot(f, pm)
	if sc, isErr := f.call(t, "file_ticket", `{"title":"a","prompt":"b"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("tickets off = %v (error %v)", sc, isErr)
	}
	if all, _ := tickets.Snapshot(); len(all) != 0 {
		t.Fatalf("tickets = %+v", all)
	}
}

// A bot set never to file is refused, and so is one past its cap of open tickets; neither files anything.
func TestFileTicketRefusesABotSetToNeverAndOnePastItsCap(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	pm = setCodeWork(t, store, pm.ID, botstore.CodeNever, 1)
	asBot(f, pm)
	if sc, isErr := f.call(t, "file_ticket", `{"title":"a","prompt":"b"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("never = %v (error %v)", sc, isErr)
	}
	pm = setCodeWork(t, store, pm.ID, botstore.CodeTodo, 1)
	asBot(f, pm)
	f.ok(t, "file_ticket", `{"title":"one","prompt":"b"}`)
	if sc, isErr := f.call(t, "file_ticket", `{"title":"two","prompt":"b"}`); !isErr || errorCode(sc) != orch.CodeConflict {
		t.Fatalf("past the cap = %v (error %v)", sc, isErr)
	}
	if all, _ := tickets.Snapshot(); len(all) != 1 || all[0].State != proto.TicketTodo {
		t.Fatalf("tickets = %+v", all)
	}
}

// A bot comments only on tickets it filed.
func TestCommentTicketTakesOnlyTheBotsOwnTickets(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	qa, err := store.CreateBot(botstore.Bot{Name: "QA"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	asBot(f, setCodeWork(t, store, pm.ID, botstore.CodeTodo, botstore.DefaultOpenAtOnce))
	f.ok(t, "file_ticket", `{"title":"one","prompt":"b"}`)
	if got := f.ok(t, "comment_ticket", `{"number":1,"text":"seen again"}`); got["commented"] != true {
		t.Fatalf("comment = %v", got)
	}
	asBot(f, qa)
	if sc, isErr := f.call(t, "comment_ticket", `{"number":1,"text":"mine now"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("another bot's ticket = %v (error %v)", sc, isErr)
	}
	all, _ := tickets.Snapshot()
	comments, err := tickets.Comments(all[0].ID)
	if err != nil || len(comments) != 1 || comments[0].Author != "PM" {
		t.Fatalf("comments = %+v, %v", comments, err)
	}
}

// list_my_tickets gives closed tickets by when they closed, not by when they were filed.
func TestListMyTicketsGivesTheLatestClosedFirst(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	setCodeWork(t, store, pm.ID, botstore.CodeTodo, 3)
	asBot(f, pm)
	f.ok(t, "file_ticket", `{"title":"older","prompt":"b"}`)
	f.ok(t, "file_ticket", `{"title":"newer","prompt":"b"}`)
	all, _ := tickets.Snapshot()
	now := time.Now()
	if err := tickets.Close(all[1].ID, proto.ClosedByUser, now); err != nil {
		t.Fatal(err)
	}
	if err := tickets.Close(all[0].ID, proto.ClosedByUser, now.Add(time.Second)); err != nil {
		t.Fatal(err)
	}
	listed := f.ok(t, "list_my_tickets", `{}`)
	closed, _ := listed["closed"].([]any)
	if len(closed) != 2 || closed[0].(map[string]any)["title"] != "older" {
		t.Fatalf("closed = %v, want older first", listed["closed"])
	}
}

// A bot starts a ticket its owner handed it, with the prompt it gives, and the ticket queues like the owner's Start.
func TestStartTicketReplacesThePromptQueuesTheTicketAndLogsIt(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	setCodeWork(t, store, pm.ID, botstore.CodeTodo, 3)
	asBot(f, pm)
	f.ok(t, "file_ticket", `{"title":"one","prompt":"first thoughts"}`)
	all, _ := tickets.Snapshot()
	if err := store.HandTicket(all[0].ID, pm.ID, 1); err != nil {
		t.Fatal(err)
	}
	if got := f.ok(t, "start_ticket", `{"number":1,"prompt":"first thoughts, plus what I know"}`); got["started"] != true || got["state"] != proto.TicketQueued {
		t.Fatalf("start_ticket = %v", got)
	}
	if got, _ := tickets.Ticket(all[0].ID); got.Prompt != "first thoughts, plus what I know" || got.State != proto.TicketQueued {
		t.Fatalf("ticket = %+v", got)
	}
	events, err := tickets.Events(all[0].ID)
	if err != nil || len(events) != 1 || events[0].Actor != "PM" || events[0].Kind != proto.EventDescribed {
		t.Fatalf("events = %+v, %v", events, err)
	}
}

// Only the bot a ticket was handed to starts it, only while it waits in To do or Queued, and only with a prompt.
func TestStartTicketRefusesATicketNotHandedToTheBotOneStartedAndAnEmptyPrompt(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	tickets := boardFixture(t, f)
	qa, err := store.CreateBot(botstore.Bot{Name: "QA"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	setCodeWork(t, store, pm.ID, botstore.CodeTodo, 3)
	asBot(f, pm)
	f.ok(t, "file_ticket", `{"title":"one","prompt":"b"}`)
	f.ok(t, "file_ticket", `{"title":"two","prompt":"b"}`)
	all, _ := tickets.Snapshot()
	call := func(args string, want string) {
		t.Helper()
		if sc, isErr := f.call(t, "start_ticket", args); !isErr || errorCode(sc) != want {
			t.Errorf("start_ticket %s = %v (error %v), want %s", args, sc, isErr, want)
		}
	}
	call(`{"number":1,"prompt":"go"}`, orch.CodeForbidden)
	if err := store.HandTicket(all[0].ID, qa.ID, 1); err != nil {
		t.Fatal(err)
	}
	call(`{"number":1,"prompt":"go"}`, orch.CodeForbidden)
	call(`{"number":9,"prompt":"go"}`, orch.CodeNotFound)
	if err := store.HandTicket(all[0].ID, pm.ID, 2); err != nil {
		t.Fatal(err)
	}
	call(`{"number":1,"prompt":"  "}`, orch.CodeInvalid)
	if err := tickets.Update(all[1].ID, func(t *proto.Ticket) { t.State = proto.TicketLive }); err != nil {
		t.Fatal(err)
	}
	if err := store.HandTicket(all[1].ID, pm.ID, 2); err != nil {
		t.Fatal(err)
	}
	call(`{"number":2,"prompt":"go"}`, orch.CodeConflict)
	if got, _ := tickets.Ticket(all[0].ID); got.Prompt != "b" || got.State != proto.TicketTodo {
		t.Fatalf("ticket after the refusals = %+v", got)
	}
}
