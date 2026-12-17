package automation

import (
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/launch"
	"pocketd/internal/proto"
)

func botWake(onlyFound bool, to string) proto.Automation {
	a := morning
	a.BotID, a.EnabledBy, a.ResultsTo, a.OnlyWhenFound = "bot_ci", botstore.Owner, to, onlyFound
	return a
}

func TestAQuietReplyIsOneThatSaysItFoundNothing(t *testing.T) {
	for reply, want := range map[string]string{
		"Quiet: Main was green, nothing to file": "Main was green, nothing to file",
		"  quiet:   all clear  ":                 "all clear",
		"Quiet":                                  "",
		"Quiet:":                                 "",
	} {
		if quiet, why := Quiet(reply); !quiet || why != want {
			t.Errorf("%q = %v, %q, want quiet with %q", reply, quiet, why, want)
		}
	}
	for _, reply := range []string{"", "Found 2 failures", "Quietly fixed it", "Not quiet: 2 failed"} {
		if quiet, _ := Quiet(reply); quiet {
			t.Errorf("%q is quiet", reply)
		}
	}
}

func TestAWakeThatReportsOnlyWhenItFoundSomethingIsToldHowToSayItFoundNothing(t *testing.T) {
	plain, only := botWake(false, ""), botWake(true, "")
	if Prompt(plain) != plain.Prompt {
		t.Errorf("a wake that always reports is told %q", Prompt(plain))
	}
	if got := Prompt(only); !strings.HasPrefix(got, only.Prompt) || !strings.Contains(got, "Quiet:") {
		t.Errorf("a wake that reports when it found something is told %q", got)
	}
	if got := Spec(only, "run1").Prompt; got != Prompt(only) {
		t.Errorf("its run starts with %q", got)
	}
}

func TestSavingKeepsWhereAWakeReportsAndRefusesWhatNoBotsWakeHas(t *testing.T) {
	db := newDB(t)
	s := open(t, db)
	a, err := s.Save(botWake(true, proto.ResultsHome), at(9, 8, 0))
	if err != nil {
		t.Fatal(err)
	}
	if got, _ := open(t, db).Automation(a.ID); got.ResultsTo != proto.ResultsHome || !got.OnlyWhenFound {
		t.Fatalf("after a restart %+v", got)
	}
	plain := morning
	plain.ResultsTo = proto.ResultsHome
	if _, err := s.Save(plain, at(9, 8, 0)); err == nil {
		t.Error("a home chat was given to an automation of no bot")
	}
	odd := botWake(false, "inbox")
	if _, err := s.Save(odd, at(9, 8, 0)); err == nil {
		t.Error("an unknown place for results was saved")
	}
}

// A run that reports only when it found something ends quiet on a reply that says it found nothing, with what the bot
// said as the why; any other wake keeps the reply as it was.
func TestARunThatFoundNothingEndsQuietOnlyForAWakeThatAskedForIt(t *testing.T) {
	for _, c := range []struct {
		name  string
		a     proto.Automation
		reply string
		quiet bool
		said  string
	}{
		{"it found nothing", botWake(true, ""), "Quiet: Main was green", true, "Main was green"},
		{"it found something", botWake(true, ""), "Two failures, filed #42", false, "Two failures, filed #42"},
		{"it did not ask", botWake(false, ""), "Quiet: Main was green", false, "Quiet: Main was green"},
	} {
		t.Run(c.name, func(t *testing.T) {
			s := openNew(t)
			a, err := s.Save(c.a, at(9, 8, 0))
			if err != nil {
				t.Fatal(err)
			}
			start := func(string, proto.Automation) launch.Result { return launch.Result{AgentID: "ag1"} }
			watch := func(string) (Seen, bool) { return Seen{Status: "done", Summary: c.reply}, true }
			run, _ := scheduler(s, at(9, 8, 30), start, watch).RunNow(a.ID)
			eventually(t, "succeeded", func() bool { return runOf(t, s, run.ID).Status == "succeeded" })
			if got := runOf(t, s, run.ID); got.Quiet != c.quiet || got.Summary != c.said {
				t.Fatalf("%+v, want quiet %v saying %q", got, c.quiet, c.said)
			}
		})
	}
}

// A wake that sends results to the Home chat puts its prompt there, behind what the chat is doing, instead of starting
// a chat of its own; one that can't be put there starts one.
func TestAWakeToTheHomeChatPostsThereAndOneThatCannotStartsANewChat(t *testing.T) {
	s := openNew(t)
	a, err := s.Save(botWake(true, proto.ResultsHome), at(9, 8, 0))
	if err != nil {
		t.Fatal(err)
	}
	var started atomic.Int32
	start := func(string, proto.Automation) launch.Result { started.Add(1); return launch.Result{AgentID: "fresh"} }
	var mu sync.Mutex
	var posted []string
	var turns []string
	var home atomic.Bool
	home.Store(true)
	sched := scheduler(s, at(9, 8, 30), start, func(string) (Seen, bool) { return Seen{Status: "done", Summary: "Ok."}, true })
	sched.Home = func(runID string, a proto.Automation) (launch.Result, int64, string, bool) {
		mu.Lock()
		defer mu.Unlock()
		posted = append(posted, Prompt(a))
		return launch.Result{AgentID: "home1", TerminalID: "t1"}, 7, "q1", home.Load()
	}
	sched.Turn = func(after int64, prompt, entry string) Watcher {
		mu.Lock()
		turns = append(turns, strings.Join([]string{prompt[:len(a.Prompt)], entry}, "|"))
		mu.Unlock()
		return func(string) (Seen, bool) { return Seen{Status: "done", Summary: "Quiet: all clear"}, true }
	}
	run, _ := sched.RunNow(a.ID)
	eventually(t, "quiet", func() bool { return runOf(t, s, run.ID).Quiet })
	got := runOf(t, s, run.ID)
	if got.AgentID != "home1" || got.TurnEntry != "q1" || started.Load() != 0 || len(posted) != 1 || !strings.Contains(posted[0], "Quiet:") || len(turns) != 1 || turns[0] != a.Prompt+"|q1" {
		t.Fatalf("run %+v, started %d, posted %q, followed %q", got, started.Load(), posted, turns)
	}
	home.Store(false)
	run, _ = sched.RunNow(a.ID)
	eventually(t, "a new chat", func() bool { return runOf(t, s, run.ID).AgentID == "fresh" })
}

// A Home chat that ends sends its queue on to the next one: a wake's run follows its turn there.
func TestAHomeWakeFollowsItsEntryToTheHomeChatThatTookItOver(t *testing.T) {
	s := openNew(t)
	a, err := s.Save(botWake(false, proto.ResultsHome), at(9, 8, 0))
	if err != nil {
		t.Fatal(err)
	}
	sched := scheduler(s, at(9, 8, 30), refuse("no"), nil)
	sched.MovedWait = 50 * time.Millisecond
	sched.Home = func(string, proto.Automation) (launch.Result, int64, string, bool) {
		return launch.Result{AgentID: "home1", TerminalID: "t1"}, 7, "q1", true
	}
	var mu sync.Mutex
	var followed []string
	sched.Turn = func(after int64, prompt, entry string) Watcher {
		mu.Lock()
		followed = append(followed, entry)
		mu.Unlock()
		return func(agent string) (Seen, bool) {
			if entry == "q1" {
				return Seen{Cancel: "Its queued message was removed"}, true
			}
			return Seen{Status: "done", Summary: "Reported."}, agent == "home2"
		}
	}
	moves := atomic.Int32{}
	sched.Moved = func(entry string) (string, string, bool) {
		return "home2", entry + "@home2", entry == "q1" && moves.Add(1) > 2
	}
	run, _ := sched.RunNow(a.ID)
	eventually(t, "succeeded", func() bool { return runOf(t, s, run.ID).Status == "succeeded" })
	mu.Lock()
	defer mu.Unlock()
	if got := runOf(t, s, run.ID); got.AgentID != "home2" || got.TurnEntry != "q1@home2" || got.Summary != "Reported." || len(followed) != 2 || followed[1] != "q1@home2" {
		t.Fatalf("run %+v, followed %v", got, followed)
	}
}

// An entry the owner removed, which no chat took over, cancels the run once the wait is up.
func TestAHomeWakeWhoseEntryWasRemovedIsCancelledOnceNothingTookItOver(t *testing.T) {
	s := openNew(t)
	a, err := s.Save(botWake(false, proto.ResultsHome), at(9, 8, 0))
	if err != nil {
		t.Fatal(err)
	}
	sched := scheduler(s, at(9, 8, 30), refuse("no"), nil)
	sched.MovedWait = 30 * time.Millisecond
	sched.Home = func(string, proto.Automation) (launch.Result, int64, string, bool) {
		return launch.Result{AgentID: "home1"}, 7, "q1", true
	}
	sched.Turn = func(int64, string, string) Watcher {
		return func(string) (Seen, bool) { return Seen{Cancel: "Its queued message was removed"}, true }
	}
	sched.Moved = func(string) (string, string, bool) { return "", "", false }
	run, _ := sched.RunNow(a.ID)
	eventually(t, "cancelled", func() bool { return runOf(t, s, run.ID).Status == "cancelled" })
	if got := runOf(t, s, run.ID); got.Why != "Its queued message was removed" || got.AgentID != "home1" {
		t.Fatalf("%+v", got)
	}
}

// A wake that moved to another Home chat has no sequence number, yet after a restart it is still followed by its
// queue entry, not by whatever turn ends in that chat.
func TestAHomeWakeThatMovedIsFollowedByItsEntryAfterARestart(t *testing.T) {
	db := newDB(t)
	s := open(t, db)
	a, err := s.Save(botWake(false, proto.ResultsHome), at(9, 8, 0))
	if err != nil {
		t.Fatal(err)
	}
	pending := func(string) (Seen, bool) { return Seen{Status: "idle", Summary: "Old.", Before: true}, true }
	before := scheduler(s, at(9, 8, 30), refuse("no"), nil)
	before.Home = func(string, proto.Automation) (launch.Result, int64, string, bool) {
		return launch.Result{AgentID: "home2", TerminalID: "t1"}, 0, "q1@home2", true
	}
	before.Turn = func(int64, string, string) Watcher { return pending }
	run, _ := before.RunNow(a.ID)
	eventually(t, "running", func() bool { return runOf(t, s, run.ID).Status == "running" })
	before.stopped.Store(true)

	var entry atomic.Value
	resumed := open(t, db)
	after := scheduler(resumed, at(9, 9, 0), nil, func(string) (Seen, bool) { return Seen{Status: "done", Summary: "Unrelated."}, true })
	after.Turn = func(_ int64, _ string, e string) Watcher {
		entry.Store(e)
		return pending
	}
	after.Resume()
	time.Sleep(30 * time.Millisecond)
	if got := runOf(t, resumed, run.ID).Status; got != "running" || entry.Load() != "q1@home2" {
		t.Fatalf("run is %q, followed entry %v", got, entry.Load())
	}
}
