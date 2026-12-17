package botstore

import "testing"

func wakeRun(bot Bot, id string, at int64) WakeRun {
	return WakeRun{ID: id, BotID: bot.ID, TicketID: "t1", TicketNumber: 42, Change: WakeMerged, Agent: "home", StartedAt: at}
}

// A wake sent twice under one key is one run, and the first one's end is the only one kept.
func TestAWakeRunIsRecordedOnceAndEndsOnce(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Ada"})
	if added, err := f.s.BeginWakeRun(wakeRun(b, "w1", 10)); err != nil || !added {
		t.Fatalf("first begin = %v, %v", added, err)
	}
	if added, err := f.s.BeginWakeRun(wakeRun(b, "w1", 20)); err != nil || added {
		t.Fatalf("second begin = %v, %v; want it ignored", added, err)
	}
	if err := f.s.EndWakeRun("w1", 30, OutcomeDone, "main is green"); err != nil {
		t.Fatal(err)
	}
	if err := f.s.EndWakeRun("w1", 40, OutcomeFailed, "late"); err != nil {
		t.Fatal(err)
	}
	runs, err := f.s.WakeRuns(b.ID)
	if err != nil || len(runs) != 1 {
		t.Fatalf("runs = %+v, %v", runs, err)
	}
	if got := runs[0]; got.StartedAt != 10 || got.EndedAt != 30 || got.Outcome != OutcomeDone || got.Summary != "main is green" {
		t.Fatalf("run = %+v, want started 10 and ended 30 done", got)
	}
}

// Only a run whose turn has not ended is open, so a restart looks at those alone.
func TestOnlyAWakeRunWithNoEndIsOpen(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Ada"})
	for i, id := range []string{"w1", "w2"} {
		if _, err := f.s.BeginWakeRun(wakeRun(b, id, int64(i+1))); err != nil {
			t.Fatal(err)
		}
	}
	if err := f.s.EndWakeRun("w1", 5, OutcomeDone, ""); err != nil {
		t.Fatal(err)
	}
	open, err := f.s.OpenWakeRuns()
	if err != nil || len(open) != 1 || open[0].ID != "w2" {
		t.Fatalf("open = %+v, %v; want only w2", open, err)
	}
}

// A bot keeps its newest wake runs and the oldest go.
func TestABotKeepsOnlyItsNewestWakeRuns(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Ada"})
	for i := range wakeRunsKept + 5 {
		if _, err := f.s.BeginWakeRun(wakeRun(b, NewID("w", 4), int64(i+1))); err != nil {
			t.Fatal(err)
		}
	}
	runs, err := f.s.WakeRuns(b.ID)
	if err != nil || len(runs) != wakeRunsKept || runs[0].StartedAt != wakeRunsKept+5 || runs[len(runs)-1].StartedAt != 6 {
		t.Fatalf("kept %d runs from %d to %d, %v", len(runs), runs[len(runs)-1].StartedAt, runs[0].StartedAt, err)
	}
}

// Deleting a bot takes its wake runs with it.
func TestDeletingABotDeletesItsWakeRuns(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Ada"})
	if _, err := f.s.BeginWakeRun(wakeRun(b, "w1", 1)); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DeleteBot(b.ID); err != nil {
		t.Fatal(err)
	}
	if open, _ := f.s.OpenWakeRuns(); len(open) != 0 {
		t.Fatalf("open after delete = %+v", open)
	}
}
