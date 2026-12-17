package mcp

import (
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

// A bot opens a goal, hands a worker work on it, and reads one goal with that task, its open criterion and no way to
// call it done; a session that is no bot can't open one.
func TestABotFollowsOneGoalAcrossItsWorkers(t *testing.T) {
	f := newFixture(t)
	if sc, isErr := f.call(t, "goal_open", `{"text":"Fix sign-in"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("no bot: %v", sc)
	}
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent", Project: "/r"})
	g := f.ok(t, "goal_open", `{"text":"Fix sign-in and prove it stays fixed","criteria":[{"text":"Sign-in works after a restart","verify":true}],"retries":1,"clientRequestId":"g1"}`)
	id := g["goalId"].(string)
	if again := f.ok(t, "goal_open", `{"text":"Fix sign-in and prove it stays fixed","criteria":[{"text":"Sign-in works after a restart","verify":true}],"retries":1,"clientRequestId":"g1"}`); again["goalId"] != id {
		t.Fatalf("a replayed open made %v, want %s", again["goalId"], id)
	}
	f.ok(t, "delegate_task", `{"task":"Fix the sign-in bug","title":"Fix sign-in","goal":"`+id+`"}`)
	got := f.ok(t, "goal_status", `{"goalId":"`+id+`"}`)
	tasks := got["tasks"].([]any)
	if len(tasks) != 1 || tasks[0].(map[string]any)["title"] != "Fix sign-in" || len(got["unmet"].([]any)) != 1 {
		t.Fatalf("goal_status = %v", got)
	}
	if sc, isErr := f.call(t, "goal_update", `{"goalId":"`+id+`","state":"done"}`); !isErr || errorCode(sc) != orch.CodeConflict {
		t.Fatalf("done with an open criterion: %v", sc)
	}
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_qa", BotID: "bot_qa", Kind: botstore.KindChat, Chain: []string{"bot_qa"}}, Root: "parent"})
	if sc, isErr := f.call(t, "goal_status", `{"goalId":"`+id+`"}`); !isErr || errorCode(sc) != orch.CodeNotFound {
		t.Fatalf("another bot read the goal: %v", sc)
	}
}
