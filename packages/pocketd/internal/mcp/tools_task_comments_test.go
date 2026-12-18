package mcp

import (
	"os"
	"path/filepath"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/statedb/dbtest"
)

// A worker reads and replies in its own task's discussion, once per commentId, and nobody reaches another worker's
// task, a hand-off or another bot's task.
func TestAWorkerCommentsOnlyOnItsOwnTask(t *testing.T) {
	f := newFixture(t)
	store := botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), filepath.Join(t.TempDir(), "state"), os.RemoveAll)
	pm, err := store.CreateBot(botstore.Bot{Name: "PM"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	qa, err := store.CreateBot(botstore.Bot{Name: "QA"}, []byte("soul"), nil, 2)
	if err != nil {
		t.Fatal(err)
	}
	f.host.bots = store
	home, err := store.NewRun(botstore.RunSpec{BotID: pm.ID, Kind: botstore.KindChat, Approver: "owner"}, "s-home", 1)
	if err == nil {
		err = store.Bind(home.ID, "t-home", "home")
	}
	worker, err2 := store.NewRun(botstore.RunSpec{Kind: botstore.KindWorker, Parent: home.ID}, "s-worker", 2)
	if err != nil || err2 != nil || store.Bind(worker.ID, "t-parent", "parent") != nil {
		t.Fatal(err, err2)
	}
	for _, q := range []string{
		`INSERT INTO delegations (task_id, parent_id, child_id, status, created_at, settled_at) VALUES ('previous', 'home', 'parent', 'completed', 1, 2)`,
		`INSERT INTO delegations (task_id, parent_id, child_id, status, created_at) VALUES ('mine', 'home', 'parent', 'working', 3)`,
		`INSERT INTO delegations (task_id, parent_id, child_id, status, created_at) VALUES ('other', 'home', 'w2', 'working', 1)`,
		`INSERT INTO delegations (task_id, parent_id, child_id, status, created_at, isolation, bot_id) VALUES ('hand', 'home', 'qa-home', 'working', 1, 'home', '` + qa.ID + `')`,
	} {
		if _, err := f.store.DB().Exec(q); err != nil {
			t.Fatal(err)
		}
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: worker.ID, BotID: pm.ID, Kind: botstore.KindWorker, Chain: []string{pm.ID}}})
	posted := f.ok(t, "task_comment", `{"taskId":"mine","text":"Kept the old endpoint","commentId":"r1"}`)
	if posted["authorKind"] != "bot" || posted["authorId"] != pm.ID {
		t.Fatalf("posted = %v", posted)
	}
	f.ok(t, "task_comment", `{"taskId":"mine","text":"Kept the old endpoint","commentId":"r1"}`)
	read := f.ok(t, "task_comments", `{"taskId":"mine"}`)
	if cs := read["comments"].([]any); len(cs) != 1 || cs[0].(map[string]any)["text"] != "Kept the old endpoint" {
		t.Fatalf("task_comments = %v", read)
	}
	for _, task := range []string{"other", "hand", "previous"} {
		if sc, isErr := f.call(t, "task_comments", `{"taskId":"`+task+`"}`); !isErr || errorCode(sc) != orch.CodeNotFound {
			t.Fatalf("read %s: %v", task, sc)
		}
		if sc, isErr := f.call(t, "task_comment", `{"taskId":"`+task+`","text":"hi"}`); !isErr || errorCode(sc) != orch.CodeNotFound {
			t.Fatalf("%s: %v", task, sc)
		}
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_qa", BotID: qa.ID, Kind: botstore.KindChat, Chain: []string{qa.ID}}})
	if sc, isErr := f.call(t, "task_comments", `{"taskId":"mine"}`); !isErr || errorCode(sc) != orch.CodeNotFound {
		t.Fatalf("another bot read it: %v", sc)
	}
}
