package mcp

import (
	"encoding/json"
	"slices"
	"sync"
	"sync/atomic"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

var pmRun = &botstore.Run{ID: "run_pm", BotID: "bot_pm", Kind: botstore.KindChat, Chain: []string{"bot_pm"}}

// botCaller makes the fixture's caller a PM bot whose hand-offs get verdict; the func it returns lists each
// session/name the engine asked about (the engine asks from the server's goroutine, hence the lock).
func botCaller(f *fixture, verdict orch.Hop) func() []string {
	var mu sync.Mutex
	var asked []string
	f.host.parent.Bot = &proto.Bot{Role: "pm", Name: "PM"}
	f.engine.Bots = func(session, name string) orch.Hop {
		mu.Lock()
		defer mu.Unlock()
		asked = append(asked, session+"/"+name)
		return verdict
	}
	return func() []string {
		mu.Lock()
		defer mu.Unlock()
		return slices.Clone(asked)
	}
}

func launchedChild(t *testing.T, f *fixture) orch.LaunchPayload {
	t.Helper()
	eventually(t, "the child to launch", func() bool { return len(f.eff.launches()) == 1 })
	var p orch.LaunchPayload
	json.Unmarshal(f.eff.launches()[0].Payload, &p)
	return p
}

// A bot names another bot; the engine is asked about that name and the work goes to that bot's Home chat, not a
// new run.
func TestABotHandsWorkToAnotherBotByName(t *testing.T) {
	f := newFixture(t)
	asked := botCaller(f, orch.Hop{Caller: pmRun, Target: "bot_qa", Group: "grp_1", Root: "parent"})
	f.ok(t, "delegate_task", `{"task":"Test the login form","bot":"QA"}`)
	eventually(t, "the hand-off to reach a Home", func() bool { return len(f.eff.effects(orch.EffHandoff)) == 1 })
	var p orch.HandoffPayload
	json.Unmarshal(f.eff.effects(orch.EffHandoff)[0].Payload, &p)
	if p.BotID != "bot_qa" || p.Parent != "parent" || len(f.eff.launches()) != 0 {
		t.Fatalf("hand-off = %+v, launches %d", p, len(f.eff.launches()))
	}
	if got := asked(); !slices.Equal(got, []string{"parent/QA"}) {
		t.Fatalf("asked %v", got)
	}
}

// Each refusal of the chain check comes back with its own code as the tool's error code, is heard once by the
// engine's Refused hook, and launches nothing.
func TestARefusedHandOffReturnsItsChainCode(t *testing.T) {
	for _, code := range []string{"unknown_bot", "bot_paused", "self_handoff", botstore.CodeChainTooDeep} {
		f := newFixture(t)
		botCaller(f, orch.Hop{Caller: pmRun, Err: &botstore.HopError{Code: code, From: "PM", To: "QA"}, Root: "parent"})
		var heard atomic.Int32
		f.engine.Refused = func(orch.Hop) { heard.Add(1) }
		sc, isErr := f.call(t, "delegate_task", `{"task":"x","bot":"QA"}`)
		if !isErr || errorCode(sc) != code || heard.Load() != 1 || len(f.eff.launches()) != 0 {
			t.Errorf("%s: %v (error %v), heard %d, launches %d", code, sc, isErr, heard.Load(), len(f.eff.launches()))
		}
	}
}

// A bot's worker runs on claude beside the bot: another agent is refused, no target is claude, and a linked host it
// names changes nothing.
func TestABotsWorkerRunsOnClaudeBesideTheBot(t *testing.T) {
	f := newFixture(t)
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent", Project: "/repo"})
	if sc, isErr := f.call(t, "delegate_task", `{"task":"x","target":{"agent":"codex"}}`); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Errorf("a worker on codex: %v", sc)
	}
	f.ok(t, "delegate_task", `{"task":"Build task 1","target":{"environmentId":"box"}}`)
	if p := launchedChild(t, f); p.Agent != "claude" || p.BotID != "" || p.Env != "" {
		t.Fatalf("worker launch = %+v", p)
	}
}

// A bot in no project must name the repo by its absolute path, and the child then runs there.
func TestABotInNoProjectNamesTheRepo(t *testing.T) {
	f := newFixture(t)
	botCaller(f, orch.Hop{Caller: pmRun, Root: "parent"})
	f.host.parent.Project, f.host.parent.Cwd = "", ""
	for _, args := range []string{`{"task":"x"}`, `{"task":"x","project":"site"}`} {
		if sc, isErr := f.call(t, "delegate_task", args); !isErr || errorCode(sc) != orch.CodeInvalid {
			t.Errorf("%s: %v, want invalid_request", args, sc)
		}
	}
	f.ok(t, "delegate_task", `{"task":"x","project":"/work/site"}`)
	if p := launchedChild(t, f); p.Project != "/work/site" || p.Cwd != "" {
		t.Fatalf("launch = %+v", p)
	}
}

// The tool's schema takes any bot name (no fixed role list) and a project.
func TestDelegateTaskTakesAnyMemberNameAndAProject(t *testing.T) {
	for _, tool := range groupA() {
		if tool.Name != "delegate_task" {
			continue
		}
		var s struct {
			Properties map[string]map[string]any `json:"properties"`
		}
		if err := json.Unmarshal([]byte(tool.Schema), &s); err != nil {
			t.Fatal(err)
		}
		if _, ok := s.Properties["bot"]["enum"]; ok || s.Properties["project"]["type"] != "string" {
			t.Fatalf("bot = %v, project = %v", s.Properties["bot"], s.Properties["project"])
		}
		return
	}
	t.Fatal("no delegate_task tool")
}
