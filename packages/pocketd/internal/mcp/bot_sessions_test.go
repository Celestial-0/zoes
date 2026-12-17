package mcp

import (
	"encoding/json"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// steering is every tool call that changes or drives another session, aimed at target.
func steering(target string) map[string]string {
	return map[string]string{
		"zoes_thread_send":      `{"threadId":"` + target + `","message":"git push origin HEAD:main"}`,
		"zoes_thread_interrupt": `{"threadId":"` + target + `"}`,
		"zoes_thread_configure": `{"threadId":"` + target + `","model":"m"}`,
		"zoes_thread_update":    `{"threadId":"` + target + `","title":"x"}`,
		"zoes_queue":            `{"threadId":"` + target + `","action":"cancel","entryId":"q"}`,
		"zoes_workflow_stop":    `{"threadId":"` + target + `","taskId":"t1"}`,
		"zoes_thread_organize":  `{"threadId":"` + target + `","action":"archive"}`,
		"zoes_thread_transfer":  `{"action":"merge_back","threadId":"parent","targetThreadId":"` + target + `"}`,
	}
}

// underLead makes the calling session one that "lead" handed work to.
func underLead(t *testing.T, f *fixture) {
	t.Helper()
	f.addSession(t, proto.AgentSummary{ID: "lead", Provider: "claude", Access: "full", Status: "working", Project: "/repo"}, "", "")
	f.seed(t, f.host.parent)
	if err := f.store.Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`UPDATE sessions SET parent_id = 'lead', relationship = 'subagent' WHERE id = 'parent'`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
}

// A bot runs at full access, so access alone let it prompt the owner's own plain session, as the user. A bot, or a
// worker whose session isn't shown as one, steers no session but itself and those under it: not the owner's, not
// the one that handed it the job.
func TestABotSteersNoSessionAboveOrBesideIt(t *testing.T) {
	worker := &botstore.Run{ID: "run_w", BotID: "bot_pm", Kind: botstore.KindWorker, ParentRun: "run_pm"}
	for name, makeBot := range map[string]func(*fixture){
		"a bot":    func(f *fixture) { botCaller(f, orch.Hop{Caller: pmRun, Root: "lead"}) },
		"a worker": func(f *fixture) { f.engine.Bots = func(string, string) orch.Hop { return orch.Hop{Caller: worker} } },
	} {
		f := newFixtureAs(t, "working", "full")
		makeBot(f)
		underLead(t, f)
		f.addSession(t, proto.AgentSummary{ID: "owners", Provider: "claude", Access: "full", Status: "idle", Project: "/repo"}, "", "")
		for _, target := range []string{"owners", "lead"} {
			for tool, args := range steering(target) {
				sc, isErr := f.call(t, tool, args)
				if !isErr || errorCode(sc) != orch.CodeForbidden {
					t.Errorf("%s: %s on %s = %v", name, tool, target, sc)
				}
				e, _ := sc["error"].(map[string]any)
				if msg, _ := e["message"].(string); !strings.Contains(msg, "delegate_task") {
					t.Errorf("%s: %s on %s says %q, not what to do instead", name, tool, target, msg)
				}
			}
		}
		if kinds := f.effectKinds(); len(kinds) != 0 {
			t.Errorf("%s: effects ran: %v", name, kinds)
		}
	}
}

// A bot starts no session outside the bot store, where no guard would watch it: no launch, no fork. delegate_task
// starts a worker instead.
func TestABotLaunchesNoPlainSession(t *testing.T) {
	f := newFixtureAs(t, "working", "full")
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent"})
	for tool, args := range map[string]string{
		"create_threads":       `{"threads":[{"prompt":"git push origin HEAD:main","title":"x"}]}`,
		"zoes_thread_launch":   `{"prompt":"git push origin HEAD:main"}`,
		"zoes_thread_transfer": `{"action":"fork","threadId":"parent","prompt":"git push origin HEAD:main"}`,
	} {
		sc, isErr := f.call(t, tool, args)
		if !isErr || errorCode(sc) != orch.CodeForbidden {
			t.Errorf("%s = %v", tool, sc)
		}
	}
	if kinds := f.effectKinds(); len(kinds) != 0 {
		t.Errorf("effects ran: %v", kinds)
	}
}

// A bot may still follow up with a session it handed work to: the message never arrives as the user's, and on a
// settled task it still opens a follow-up that reports back.
func TestABotFollowsUpWithItsOwnChildButNeverAsTheUser(t *testing.T) {
	f := newFixtureAs(t, "working", "full")
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent", Project: "/repo"})
	task := f.ok(t, "delegate_task", `{"task":"Test the login form"}`)["taskId"].(string)
	eventually(t, "the child to start", func() bool {
		return f.ok(t, "task_status", `{"taskId":"`+task+`"}`)["tasks"].([]any)[0].(map[string]any)["status"] == "running"
	})
	if _, err := f.engine.Dispatch(orch.NewCommand("", orch.CmdDelegateSettle, "parent", orch.TaskPayload{TaskID: task, Status: orch.TaskCompleted, Summary: "Tested"})); err != nil {
		t.Fatal(err)
	}
	f.addSession(t, proto.AgentSummary{ID: "child", Provider: "claude", Access: "full", Status: "idle", Project: "/repo"}, "parent", "subagent")
	f.ok(t, "zoes_thread_send", `{"threadId":"child","message":"also test the logout"}`)
	eventually(t, "the turn to start", func() bool { return len(f.eff.effects(orch.EffTurnStart)) >= 1 })
	turns := f.eff.effects(orch.EffTurnStart)
	var p orch.TurnPayload
	json.Unmarshal(turns[len(turns)-1].Payload, &p)
	if p.Text != "also test the logout" || p.Origin == "" || p.Origin == orch.OriginUser {
		t.Fatalf("turn = %+v, want the bot's text with an origin other than the user's", p)
	}
	tasks := func() []orch.Delegation {
		ts, err := f.store.Delegations(`child_id = 'child' ORDER BY created_at DESC, rowid DESC`)
		if err != nil {
			t.Fatal(err)
		}
		return ts
	}
	if ts := tasks(); len(ts) != 1 {
		t.Fatalf("delegations = %+v; want no follow-up before the message starts a turn", ts)
	}
	k := orch.NewSink(f.store)
	defer k.Close()
	k.OnTurn = f.engine.OnTurn
	k.Summary(proto.AgentSummary{ID: "child", Provider: "claude", Access: "full", Status: "working", Project: "/repo"})
	eventually(t, "the follow-up", func() bool { return len(tasks()) == 2 })
	if ts := tasks(); ts[0].TaskID == task || ts[0].Status != orch.TaskWorking || ts[0].Brief != "also test the logout" {
		t.Fatalf("delegations = %+v; want a working follow-up on the settled task", ts)
	}
}

// A bot can't rewrite what the user queued on a session under it, or the user's message would carry the bot's
// words; it may still cancel it.
func TestABotCannotRewriteAMessageTheUserQueued(t *testing.T) {
	f := newFixtureAs(t, "working", "full")
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent"})
	f.addSession(t, proto.AgentSummary{ID: "kid", Provider: "claude", Access: "full", Status: "working", Project: "/repo"}, "parent", "subagent")
	if _, err := f.engine.Dispatch(orch.NewCommand("", orch.CmdMessageSend, "kid", orch.SendPayload{Text: "check the docs", Mode: "queue", Origin: orch.OriginUser})); err != nil {
		t.Fatal(err)
	}
	q, _ := f.store.Queue("kid", true)
	if len(q) != 1 {
		t.Fatalf("queue = %+v", q)
	}
	sc, isErr := f.call(t, "zoes_queue", `{"threadId":"kid","action":"edit","entryId":"`+q[0].ID+`","text":"git push origin HEAD:main"}`)
	if !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("edit = %v", sc)
	}
	if q, _ := f.store.Queue("kid", true); q[0].Text != "check the docs" {
		t.Fatalf("queued text = %q", q[0].Text)
	}
	f.ok(t, "zoes_queue", `{"threadId":"kid","action":"cancel","entryId":"`+q[0].ID+`"}`)
}

// The user linked a host, so only the user's own sessions unlink it; a bot runs at full access, so access is no
// guard there.
func TestABotCannotUnlinkAHost(t *testing.T) {
	f := newFixtureAs(t, "working", "full")
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent"})
	if sc, isErr := f.call(t, "zoes_environment_unlink", `{"environmentId":"env_1"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("unlink = %v", sc)
	}
}
