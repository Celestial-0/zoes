package orchhost

import (
	"context"
	"slices"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/botstore"
	"pocketd/internal/broker"
	"pocketd/internal/github"
	"pocketd/internal/hub"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// workFixture is the bots fixture with an engine and a broker, where agent-pm is the PM's Home chat.
func workFixture(t *testing.T) (*botsFixture, *agent.Agent) {
	t.Helper()
	f := newBotsFixture(t)
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	e := orch.NewEngine(store, f.h)
	t.Cleanup(e.Close)
	f.h.SetEngine(e)
	f.h.Broker = broker.New(hub.New())
	if err := store.MarkHome("agent-pm", f.pm.ID, 1); err != nil {
		t.Fatal(err)
	}
	return f, f.h.Registry.Add("agent-pm", "/r", "claude", nil)
}

func until(t *testing.T, what string, ok func() bool) {
	t.Helper()
	for deadline := time.Now().Add(3 * time.Second); !ok(); time.Sleep(5 * time.Millisecond) {
		if time.Now().After(deadline) {
			t.Fatal("no " + what)
		}
	}
}

func TestAsksWaitingTogetherSayTheirPlaceInTheChat(t *testing.T) {
	f, pm := workFixture(t)
	f.h.Broker.OnAsk = func(r proto.PermissionRequest) { f.h.RecordAsk(r, "") }
	f.h.Broker.OnClose = func(r proto.PermissionRequest, answer string, _ map[string]string) { f.h.RecordAsk(r, answer) }
	ask := func(agent, tool string) {
		n := len(f.h.Broker.Open())
		go f.h.Broker.AskFor(t.Context(), proto.PermissionRequest{AgentID: agent, ToolName: tool, Detail: proto.ToolDetail{Kind: "shell", Command: "ls"}}, "", time.Minute)
		until(t, "ask", func() bool { return len(f.h.Broker.Open()) > n })
	}
	asks := func() []proto.Ask {
		var out []proto.Ask
		items, _ := pm.Timeline.Page(0, 99)
		for _, it := range items {
			out = append(out, *it.Ask)
		}
		return out
	}
	ask("agent-pm", "Bash")
	until(t, "item for the first", func() bool { return len(asks()) == 1 && asks()[0].Of == nil })
	ask("agent-pm", "Edit")
	ask("agent-pm", "AskUserQuestion")
	ask("agent-qa", "Bash")
	until(t, "places", func() bool {
		a := asks()
		return len(a) == 2 && a[0].Of != nil && *a[0].Of == proto.AskPlace{N: 1, Total: 2} && *a[1].Of == proto.AskPlace{N: 2, Total: 2}
	})
	f.h.Broker.Resolve(asks()[0].RequestID, broker.Answer{Decision: "allow"})
	if a := asks(); a[0].Answer != proto.AnswerOnce || a[0].Of != nil || a[1].Of != nil || a[1].Answer != "" {
		t.Fatalf("%+v", a)
	}
}

func TestAStartCardClosesWithTheWorkItAsksAbout(t *testing.T) {
	f, _ := workFixture(t)
	task := orch.Delegation{TaskID: "t1", ParentID: "agent-pm", Title: "Build", Status: orch.TaskQueued, AwaitsStart: true}
	f.h.Changed(task)
	f.h.Changed(task)
	until(t, "card", func() bool { return len(f.h.Broker.Open()) == 1 })
	task.Status = orch.TaskCancelled
	f.h.Changed(task)
	until(t, "end of the card", func() bool { return len(f.h.Broker.Open()) == 0 })
}

func TestAProofFlagsSkippedTestsAndFilesOutsideTheBotsFolders(t *testing.T) {
	f, _ := workFixture(t)
	if err := f.h.engine.Store().Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO sessions (id, cwd, branch, created_at) VALUES ('kid', '/w/fix', 'fix', 1);
			INSERT INTO delegations (task_id, parent_id, child_id, title, agent, brief, isolation, mode, status, access, completion_wake, delivery, created_at)
			VALUES ('t1', 'agent-pm', 'kid', 'Fix', 'claude', 'b', 'worktree', 'async', 'completed', 'full', 'settled_only', 'none', 1)`)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if _, err := f.h.Bots.UpdateBot(f.pm.ID, botstore.BotPatch{KeepTo: &[]string{"web"}}); err != nil {
		t.Fatal(err)
	}
	read := github.Proof{PR: &proto.PR{Number: 7, URL: "https://github.com/acme/site/pull/7", Base: "main", Head: "abc", Mergeable: "MERGEABLE", Additions: 3}, Behind: 2, Changed: 2, Files: []string{"web/a.ts", "api/b.go"}, Skipped: []string{"TestB"}}
	var problem github.Problem
	f.h.ReadProof = func(_ context.Context, tree string) (github.Proof, github.Problem) {
		if tree != "/w/fix" {
			t.Errorf("read %s", tree)
		}
		return read, problem
	}
	p, err := f.h.Proof(t.Context(), f.pm.ID, "t1")
	if err != nil || p.PR.Head != "fix" || p.Behind != 2 || *p.Diff != (proto.WorkDiff{Additions: 3, Files: 2}) || len(p.Flags) != 2 || p.Flags[0].Text != "TestB" || !slices.Equal(p.Flags[1].Paths, []string{"api/b.go"}) {
		t.Fatalf("%+v, %v", p, err)
	}
	problem = github.Failed
	if p, err := f.h.Proof(t.Context(), f.pm.ID, "t1"); err != nil || p.Problem != "failed" || p.PR == nil || p.Checks != nil || len(p.Flags) != 0 {
		t.Fatalf("with GitHub down: %+v, %v", p, err)
	}
	if _, err := f.h.Proof(t.Context(), f.qa.ID, "t1"); orch.AsFailure(err).Code != orch.CodeNotFound {
		t.Fatalf("another bot's worker: %v", err)
	}
}
