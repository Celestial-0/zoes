package orchhost

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"pocketd/internal/agent"
	"pocketd/internal/hub"
	"reflect"
	"runtime"
	"strings"
	"testing"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/config"
	"pocketd/internal/launch"
	"pocketd/internal/mcp"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/timeline"
)

func TestClaudeGetsItsTokenFromAPrivateFileNotArgv(t *testing.T) {
	dir := t.TempDir()
	store, err := orch.OpenPath(filepath.Join(dir, "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	tokens := mcp.NewTokens(store)
	h := &Host{Tokens: tokens, StateDir: dir, URL: "http://127.0.0.1:1/mcp"}

	flags := h.ClaudeFlags("t1", "claude")
	path := filepath.Join(dir, "mcp", "t1.json")
	if strings.Join(flags, " ") != "--mcp-config="+path+" --allowedTools=mcp__zoes__*" {
		t.Fatalf("flags = %v", flags)
	}
	info, err := os.Stat(path)
	// Windows has no mode bits.
	if err != nil || runtime.GOOS != "windows" && info.Mode().Perm() != 0o600 {
		t.Fatalf("config: %v, mode %v", err, info.Mode())
	}
	var cfg struct {
		McpServers map[string]struct {
			Headers map[string]string `json:"headers"`
		} `json:"mcpServers"`
	}
	raw, _ := os.ReadFile(path)
	json.Unmarshal(raw, &cfg)
	token, _ := strings.CutPrefix(cfg.McpServers["zoes"].Headers["Authorization"], "Bearer ")
	if g, err := tokens.Resolve(token); err != nil || g.Terminal != "t1" {
		t.Fatalf("token resolves to %+v, %v", g, err)
	}
	if strings.Contains(strings.Join(flags, " "), token) {
		t.Fatal("token in argv")
	}
	if h.ClaudeFlags("t2", "codex") != nil {
		t.Fatal("flags for a non-Claude agent")
	}
}

func TestAChildStartsInPlanModeWhenItsParentIsInIt(t *testing.T) {
	reg := agent.NewRegistry(hub.New())
	reg.Add("planner", "/r", "claude", nil).SetTerminal("t-plan")
	reg.Add("doer", "/r", "claude", nil).SetTerminal("t-do")
	h := &Host{Registry: reg, Planning: func(terminal string) bool { return terminal == "t-plan" }}
	for parent, want := range map[string]bool{"planner": true, "doer": false, "": false, "gone": false} {
		if got := h.planning(parent); got != want {
			t.Errorf("planning(%q) = %v", parent, got)
		}
	}
}

func TestRenamingASessionOnAHostIsRefusedAsUnsupported(t *testing.T) {
	h := &Host{Registry: agent.NewRegistry(hub.New())}
	payload, _ := json.Marshal(orch.TitlePayload{Title: "Better"})
	_, err := h.Run(context.Background(), orch.Effect{Kind: orch.EffRename, Lane: "devbox/a2", Payload: payload})
	if f := orch.AsFailure(err); err == nil || f.Code != orch.CodeUnsupported || !strings.Contains(f.Message, "devbox") {
		t.Fatalf("err = %v, want unsupported naming devbox", err)
	}
}

func TestAnUpgradeHoldsTheBackgroundTasksAnAgentDeclaredAgain(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	err = store.Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO held (session_id, task_id, until_at) VALUES ('a', 'bg_1', ?)`, time.Now().Add(time.Hour).UnixMilli())
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	reg := agent.NewRegistry(hub.New())
	a := reg.Add("a", "/r", "claude", nil)
	h := &Host{Registry: reg}
	h.SetEngine(orch.NewEngine(store, nil))

	h.Rehold(true)

	a.Working()
	a.TurnEnded(false)
	if got := a.Turn(); got != "working" {
		t.Fatalf("the turn ended as %s with its background task running", got)
	}
}

func TestAnUpgradeDoesntHoldABackgroundTaskThatEndedBeforeIt(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	err = store.Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO held (session_id, task_id, until_at) VALUES ('a', 'b1', ?)`, time.Now().Add(time.Hour).UnixMilli())
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	sink := orch.NewSink(store)
	defer sink.Close()
	reg := agent.NewRegistry(hub.New())
	reg.Sink = sink
	a := reg.Add("a", "/r", "claude", nil)
	a.Working()
	a.Record(timeline.Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"make e2e","run_in_background":true}`)})
	a.Record(timeline.Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"})
	a.Hold([]string{"b1"}, true, time.Hour)
	a.Record(timeline.Event{Kind: "tool_end", TaskID: "b1", OK: true})
	a.TurnEnded(false)
	sink.Flush()
	h := &Host{Registry: reg}
	h.SetEngine(orch.NewEngine(store, nil))

	h.Rehold(true)

	a.Working()
	a.TurnEnded(false)
	if got := a.Turn(); got == "working" {
		t.Fatal("the turn waits on a task that ended before the upgrade")
	}
}

func TestAColdRestartDropsTheBackgroundTasksItsAgentsNoLongerRun(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	err = store.Tx(func(tx *orch.Tx) error {
		_, err := tx.Exec(`INSERT INTO held (session_id, task_id, until_at) VALUES ('a', 'bg_1', ?)`, time.Now().Add(time.Hour).UnixMilli())
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	reg := agent.NewRegistry(hub.New())
	a := reg.Add("a", "/r", "claude", nil)
	h := &Host{Registry: reg}
	h.SetEngine(orch.NewEngine(store, nil))

	h.Rehold(false)

	a.Working()
	a.TurnEnded(false)
	if got := a.Turn(); got == "working" {
		t.Fatal("the resumed agent's turn waits on a task its old process ran")
	}
	if tasks, _, _ := store.Held(); len(tasks) != 0 {
		t.Fatalf("held %v after a cold restart", tasks)
	}
}

func TestOnlyAProjectThatIsAGitRepositoryCountsAsInsideGit(t *testing.T) {
	folder, repo := t.TempDir(), t.TempDir()
	if err := os.Mkdir(filepath.Join(repo, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	f := registry.File{Projects: []string{folder, repo}}
	if !outsideGit(f, filepath.Join(folder, "src")) {
		t.Error("a folder Project counted as a git repository")
	}
	if outsideGit(f, repo) {
		t.Error("a repository Project counted as outside git")
	}
	if outsideGit(f, "/nowhere") {
		t.Error("a cwd in no Project counted as outside git")
	}
}

func TestAHiredBotJoinsItsParentsTeamAndRunsAsItsAgentOnClaude(t *testing.T) {
	reg := agent.NewRegistry(hub.New())
	reg.Add("pm", "/r", "claude", nil).SetBot(&proto.Bot{Role: "pm", Name: "PM", Team: "team-a1"})
	reg.Add("solo", "/r", "claude", nil)
	h := &Host{Registry: reg}
	if b, err := h.bot(orch.LaunchPayload{Agent: "claude", Parent: "solo", Bot: "qa"}); err != nil || !reflect.DeepEqual(b, &bots.Bot{Role: bots.QA}) {
		t.Fatalf("a bot hired outside a team: %+v, %v", b, err)
	}
	b, err := h.bot(orch.LaunchPayload{Agent: "claude", Parent: "pm", Bot: "dev"})
	if err != nil || !reflect.DeepEqual(b, &bots.Bot{Role: bots.Dev, Team: "team-a1"}) {
		t.Fatalf("%+v, %v", b, err)
	}
	teams := filepath.Join(t.TempDir(), bots.TeamsDir)
	spec := proto.LaunchSpec{Project: "/r", Checkout: proto.Checkout{Worktree: "/r"}, Provider: "claude", Access: "auto", Chat: true, Bot: b}
	argv, f := launch.Argv(spec, "", config.DefaultArgs("claude"), launch.Bots{Plugin: "/p", Teams: teams})
	if f != nil {
		t.Fatal(f)
	}
	got := strings.Join(argv, " ")
	if !strings.HasPrefix(got, "claude ") || !strings.Contains(got, " --agent software-house:dev ") || !strings.Contains(got, " --add-dir "+filepath.Join(teams, "team-a1")+" ") {
		t.Fatalf("argv %q", argv)
	}
}

// Fable's interrogate, finding 1: the PM calls delegate_task with the tool's older role and no bot. Started, the
// child would have no plugin, so no guard hook, and would push with the user's own GitHub login.
func TestASessionABotStartsWithDelegateTaskRunsUnderTheGuardToo(t *testing.T) {
	reg := agent.NewRegistry(hub.New())
	reg.Add("pm", "/r", "claude", nil).SetBot(&proto.Bot{Role: "pm", Name: "PM", Team: "team-a1"})
	h := &Host{Registry: reg}
	p, _ := json.Marshal(orch.LaunchPayload{Agent: "claude", Parent: "pm", Prompt: "Implement the login form", Access: "auto"})
	_, err := h.Run(context.Background(), orch.Effect{Kind: orch.EffLaunch, Payload: p})
	if f := orch.AsFailure(err); f == nil || f.Code != orch.CodeInvalid || !strings.Contains(f.Message, "hires with bot") {
		t.Fatalf("the PM's child that is no bot launched: %v", err)
	}
	if b, err := h.bot(orch.LaunchPayload{Agent: "claude", Parent: "pm", Prompt: "Implement the login form", Bot: "dev"}); err != nil || b.Team != "team-a1" {
		t.Fatalf("hired as a dev: %+v, %v", b, err)
	}
}

func TestASessionThatIsNoBotStillStartsAChildThatIsNoBot(t *testing.T) {
	reg := agent.NewRegistry(hub.New())
	reg.Add("solo", "/r", "claude", nil)
	h := &Host{Registry: reg}
	for _, parent := range []string{"solo", "", "gone"} {
		if b, err := h.bot(orch.LaunchPayload{Agent: "claude", Parent: parent, Prompt: "go"}); b != nil || err != nil {
			t.Errorf("parent %q: %+v, %v", parent, b, err)
		}
	}
}
