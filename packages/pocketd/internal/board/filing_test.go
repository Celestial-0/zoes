package board

import (
	"errors"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func filing(title string, queue bool) Filing {
	return Filing{BotID: "bot_ci", BotName: "CI Watch", RunAt: 42, Title: title, Prompt: "fix " + title,
		Provider: "claude", Folder: abs("/repo"), Queue: queue, Cap: 3}
}

func TestABotsTicketLandsWhereItsSettingSaysAndRemembersWhoFiledIt(t *testing.T) {
	db := newDB(t)
	s := open(t, db)
	todo, filed, err := s.File(filing("Fix flaky login test", false), at)
	if err != nil || !filed {
		t.Fatalf("File = %v, %v", filed, err)
	}
	queued, _, err := s.File(filing("Bump react-native", true), at)
	if err != nil {
		t.Fatal(err)
	}
	if todo.State != proto.TicketTodo || queued.State != proto.TicketQueued {
		t.Fatalf("states = %q, %q; want todo, queued", todo.State, queued.State)
	}
	again := open(t, db)
	got, _ := again.Snapshot()
	if len(got) != 2 || got[0].FiledBy != "bot_ci" || got[0].FiledByName != "CI Watch" || got[0].FiledRunAt != 42 {
		t.Fatalf("reloaded = %+v", got)
	}
}

func TestTheSameProblemFiledAgainCommentsOnTheOpenTicket(t *testing.T) {
	s := openNew(t)
	first, _, err := s.File(filing("Fix flaky login test", false), at)
	if err != nil {
		t.Fatal(err)
	}
	f := filing("  fix FLAKY login test ", false)
	f.Prompt = "It failed again on run 37."
	second, filed, err := s.File(f, at)
	if err != nil || filed || second.ID != first.ID {
		t.Fatalf("File again = %v, %v, %q; want the open ticket %q", filed, err, second.ID, first.ID)
	}
	if tickets, _ := s.Snapshot(); len(tickets) != 1 {
		t.Fatalf("tickets = %d, want 1", len(tickets))
	}
	comments, err := s.Comments(first.ID)
	if err != nil || len(comments) != 1 || comments[0].Body != "It failed again on run 37." || comments[0].Author != "CI Watch" {
		t.Fatalf("comments = %+v, %v", comments, err)
	}
}

func TestABotPastItsOpenTicketCapIsRefusedUntilOneCloses(t *testing.T) {
	s := openNew(t)
	var tickets []proto.Ticket
	for _, title := range []string{"one", "two", "three"} {
		x, _, err := s.File(filing(title, false), at)
		if err != nil {
			t.Fatal(err)
		}
		tickets = append(tickets, x)
	}
	_, _, err := s.File(filing("four", false), at)
	var many TooMany
	if !errors.As(err, &many) || many.Open != 3 {
		t.Fatalf("fourth = %v, want TooMany{3}", err)
	}
	if err := s.Close(tickets[0].ID, proto.ClosedByUser, at); err != nil {
		t.Fatal(err)
	}
	if _, filed, err := s.File(filing("four", false), at); err != nil || !filed {
		t.Fatalf("after a close = %v, %v", filed, err)
	}
}

func TestAClosedTicketWithTheSameTitleIsNoReasonNotToFileAgain(t *testing.T) {
	s := openNew(t)
	first, _, _ := s.File(filing("Fix flaky login test", false), at)
	if err := s.Close(first.ID, proto.ClosedByUser, at); err != nil {
		t.Fatal(err)
	}
	second, filed, err := s.File(filing("Fix flaky login test", false), at)
	if err != nil || !filed || second.ID == first.ID {
		t.Fatalf("File = %v, %v", filed, err)
	}
}

func TestAPromptTooLongForACommentOnTheOpenTicketSaysWhichTicketItIs(t *testing.T) {
	s := openNew(t)
	f := filing("Fix flaky login test", false)
	f.Prompt = strings.Repeat("x", proto.MaxTicketComment+1)
	first, _, err := s.File(f, at)
	if err != nil {
		t.Fatal(err)
	}
	_, filed, err := s.File(f, at)
	var open AlreadyOpen
	if filed || !errors.As(err, &open) || open.Number != first.Number {
		t.Fatalf("File again = %v, %v; want AlreadyOpen #%d", filed, err, first.Number)
	}
}
