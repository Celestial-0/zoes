package main

import (
	"testing"
	"testing/synctest"

	"pocketd/internal/orch"
)

func TestABusySessionsWorkIsShownOnceASecond(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		shown := make(chan string, 10)
		hear := workShown(func(session string) { shown <- session })
		for range 5 {
			hear("a")
		}
		if got := <-shown; got != "a" || len(shown) != 0 {
			t.Fatalf("%q, then %d more", got, len(shown))
		}
		hear("a")
		if got := <-shown; got != "a" {
			t.Fatalf("the work after it: %q", got)
		}
	})
}

func TestAChangeHeardLateTellsTheTaskAsItIsByThen(t *testing.T) {
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	status := func(to string) {
		if err := store.Tx(func(tx *orch.Tx) error {
			_, err := tx.Exec(`INSERT INTO delegations (task_id, parent_id, title, agent, brief, isolation, mode, status, access, completion_wake, delivery, created_at)
				VALUES ('t1', 'p', 'Fix', 'claude', 'b', 'worktree', 'async', ?1, 'full', 'settled_only', 'none', 1) ON CONFLICT (task_id) DO UPDATE SET status = ?1`, to)
			return err
		}); err != nil {
			t.Fatal(err)
		}
	}
	status(orch.TaskWorking)
	news := taskNews{store: store}
	begun, late := make(chan bool), make(chan string, 2)
	go news.tell("t1", func(d orch.Delegation) {
		begun <- true
		status(orch.TaskCompleted)
		late <- d.Status
	})
	<-begun
	news.tell("t1", func(d orch.Delegation) { late <- d.Status })
	if first, last := <-late, <-late; first != orch.TaskWorking || last != orch.TaskCompleted {
		t.Fatalf("told %s, then %s", first, last)
	}
}
