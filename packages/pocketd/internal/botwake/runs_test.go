package botwake

import (
	"context"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/statedb"
)

type wakeFixture struct {
	store *botstore.Store
	bot   botstore.Bot
	runs  *Runs
	seen  chan automation.Seen
	gone  bool
}

// newRuns follows the turns of a wake over a watcher the test feeds, one look at a time.
func newRuns(t *testing.T) *wakeFixture {
	t.Helper()
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	store := botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil })
	b, err := store.CreateBot(botstore.Bot{Name: "CI"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	f := &wakeFixture{store: store, bot: b, seen: make(chan automation.Seen, 8)}
	f.runs = &Runs{Bots: store, Now: time.Now, Poll: time.Millisecond,
		Watch: func(int64, string, string) automation.Watcher {
			var last automation.Seen
			return func(string) (automation.Seen, bool) {
				select {
				case last = <-f.seen:
				default:
				}
				return last, !f.gone
			}
		}}
	return f
}

func (f *wakeFixture) begin(t *testing.T) {
	t.Helper()
	d := Due{Bot: f.bot, Ticket: ticket("t1", f.bot.ID, proto.TicketClosed, "", proto.ClosedMerged), Change: botstore.WakeMerged}
	f.runs.Begin(t.Context(), d, "t1_merged", "Ticket #42 was merged.", Sent{Agent: "home", After: 4, Entry: "q1"})
}

func (f *wakeFixture) ended(t *testing.T) botstore.WakeRun {
	t.Helper()
	var runs []botstore.WakeRun
	for range 500 {
		runs, _ = f.store.WakeRuns(f.bot.ID)
		if len(runs) == 1 && runs[0].EndedAt != 0 {
			return runs[0]
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatalf("the wake run never ended: %+v", runs)
	return botstore.WakeRun{}
}

// A wake's turn is a run that ends done with what the bot said last once its chat is back to idle after replying.
func TestAWakeRunEndsDoneWithWhatTheBotSaidLast(t *testing.T) {
	f := newRuns(t)
	f.begin(t)
	f.seen <- automation.Seen{Status: "working", Before: true}
	f.seen <- automation.Seen{Status: "idle", Answered: true, Summary: "main is green again"}
	if got := f.ended(t); got.Outcome != botstore.OutcomeDone || got.Summary != "main is green again" || got.Agent != "home" || got.TicketNumber != 42 {
		t.Fatalf("run = %+v, want done with its summary", got)
	}
}

// A turn lost in a crash is a failed run that says why.
func TestAWakeRunWhoseTurnWasLostFailsWithTheReason(t *testing.T) {
	f := newRuns(t)
	f.begin(t)
	f.seen <- automation.Seen{Fail: "Its turn was lost in a crash"}
	if got := f.ended(t); got.Outcome != botstore.OutcomeFailed || got.Summary != "Its turn was lost in a crash" {
		t.Fatalf("run = %+v, want failed with the reason", got)
	}
}

// A chat that closes under a turn ends the run as failed.
func TestAWakeRunWhoseChatWentAwayFails(t *testing.T) {
	f := newRuns(t)
	f.gone = true
	f.begin(t)
	if got := f.ended(t); got.Outcome != botstore.OutcomeFailed || got.Summary != "Session closed" {
		t.Fatalf("run = %+v, want failed, session closed", got)
	}
}

// A run a restart left open is followed again from what the store kept of its turn.
func TestAWakeRunARestartLeftOpenIsFollowedAgain(t *testing.T) {
	f := newRuns(t)
	if _, err := f.store.BeginWakeRun(botstore.WakeRun{ID: "w1", BotID: f.bot.ID, TicketID: "t1", Change: botstore.WakeMerged, Agent: "home", StartedAt: 1}); err != nil {
		t.Fatal(err)
	}
	f.seen <- automation.Seen{Status: "idle", Answered: true, Summary: "noted"}
	f.runs.Resume(context.Background())
	if got := f.ended(t); got.Outcome != botstore.OutcomeDone || got.Summary != "noted" {
		t.Fatalf("run = %+v, want done", got)
	}
}

// moving gives each watch a look of its own by the entry it follows: the old chat's entry is gone, the new one's turn
// ends after one look working.
func (f *wakeFixture) moving(moved func(entry string) (string, string, bool)) *[]string {
	var follows []string
	var mu sync.Mutex
	f.runs.Moved, f.runs.MovedWait = moved, 50*time.Millisecond
	f.runs.Watch = func(after int64, prompt, entry string) automation.Watcher {
		mu.Lock()
		follows = append(follows, entry)
		mu.Unlock()
		looks := 0
		return func(agent string) (automation.Seen, bool) {
			if entry == "q1" {
				return automation.Seen{Cancel: "Its queued message was removed"}, true
			}
			looks++
			if looks == 1 {
				return automation.Seen{Status: "working", Before: true}, true
			}
			return automation.Seen{Status: "idle", Answered: true, Summary: "main is green again"}, agent == "home2"
		}
	}
	return &follows
}

// A Home chat that ends sends its queue on to the next one; the wake run follows its turn there and, kept in the
// store, a restart does too.
func TestAWakeRunFollowsItsEntryToTheHomeChatThatTookItOver(t *testing.T) {
	f := newRuns(t)
	follows := f.moving(func(entry string) (string, string, bool) { return "home2", entry + "@home2", entry == "q1" })
	f.begin(t)
	got := f.ended(t)
	if got.Outcome != botstore.OutcomeDone || got.Summary != "main is green again" || got.Agent != "home2" || got.TurnEntry != "q1@home2" {
		t.Fatalf("run = %+v, want done in home2 as q1@home2", got)
	}
	if len(*follows) != 2 || (*follows)[1] != "q1@home2" {
		t.Fatalf("watched entries = %v, want q1 then q1@home2", *follows)
	}
}

// Between the old entry's removal and the resend landing there is a moment when it is nowhere: the run waits for it.
func TestAWakeRunWaitsForTheMovedEntryToLand(t *testing.T) {
	f := newRuns(t)
	calls := 0
	f.moving(func(entry string) (string, string, bool) {
		calls++
		return "home2", entry + "@home2", calls > 3 && entry == "q1"
	})
	f.begin(t)
	if got := f.ended(t); got.Outcome != botstore.OutcomeDone || got.Agent != "home2" {
		t.Fatalf("run = %+v, want done in home2", got)
	}
}

// An entry the owner removed, which no chat took over, fails the run once the wait is up.
func TestAWakeRunWhoseEntryWasRemovedFailsOnceNothingTookItOver(t *testing.T) {
	f := newRuns(t)
	f.moving(func(string) (string, string, bool) { return "", "", false })
	f.begin(t)
	if got := f.ended(t); got.Outcome != botstore.OutcomeFailed || got.Summary != "Its queued message was removed" || got.Agent != "home" {
		t.Fatalf("run = %+v, want failed, removed, in home", got)
	}
}

// The rebinding is stored, so a restart follows the turn in the chat it moved to.
func TestAWakeRunKeepsTheChatItMovedTo(t *testing.T) {
	f := newRuns(t)
	f.moving(func(entry string) (string, string, bool) { return "home2", entry + "@home2", entry == "q1" })
	f.runs.Watch = func(after int64, prompt, entry string) automation.Watcher {
		return func(string) (automation.Seen, bool) {
			if entry == "q1" {
				return automation.Seen{Cancel: "Its queued message was removed"}, true
			}
			return automation.Seen{Status: "working", Before: true}, true
		}
	}
	f.begin(t)
	var open []botstore.WakeRun
	for range 500 {
		if open, _ = f.store.OpenWakeRuns(); len(open) == 1 && open[0].Agent == "home2" {
			break
		}
		time.Sleep(5 * time.Millisecond)
	}
	if len(open) != 1 || open[0].Agent != "home2" || open[0].TurnEntry != "q1@home2" || open[0].TurnAfter != 0 {
		t.Fatalf("open runs = %+v, want one in home2 as q1@home2", open)
	}
}

// A wake that reports only when it found something ends quiet on a reply that says it found nothing, with the why as
// the line; one that always reports keeps the reply as it was.
func TestATicketWakeThatFoundNothingEndsQuietOnlyWhenTheBotAskedForIt(t *testing.T) {
	for _, c := range []struct {
		name      string
		onlyFound bool
		outcome   string
		line      string
	}{
		{"asked for", true, botstore.OutcomeQuiet, "main is green"},
		{"not asked for", false, botstore.OutcomeDone, "Quiet: main is green"},
	} {
		t.Run(c.name, func(t *testing.T) {
			f := newRuns(t)
			if _, err := f.store.UpdateBot(f.bot.ID, botstore.BotPatch{TicketOnlyFound: &c.onlyFound}); err != nil {
				t.Fatal(err)
			}
			f.begin(t)
			f.seen <- automation.Seen{Status: "working", Before: true}
			f.seen <- automation.Seen{Status: "idle", Answered: true, Summary: "Quiet: main is green"}
			if got := f.ended(t); got.Outcome != c.outcome || got.Summary != c.line {
				t.Fatalf("run = %+v, want %s saying %q", got, c.outcome, c.line)
			}
		})
	}
}
