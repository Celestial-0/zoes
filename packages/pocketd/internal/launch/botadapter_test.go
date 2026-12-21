package launch

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/agent"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/config"
	"pocketd/internal/hub"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/state"
	"pocketd/internal/statedb/dbtest"
)

// startOn starts bot as a root chat run on provider at access, and gives the spec start left and the run it made.
func startOn(t *testing.T, b Bots, s *botstore.Store, provider string, bot *bots.Bot, access string) (proto.LaunchSpec, botstore.Run) {
	t.Helper()
	sp := spec(provider, access, false)
	sp.Chat, sp.Bot = true, bot
	if f := b.start(&sp, 1); f != nil {
		t.Fatal(f)
	}
	run, err := s.Run(sp.Bot.Run)
	if err != nil {
		t.Fatal(err)
	}
	return sp, run
}

// A Codex bot's argv is codex's own app-server line, at ask, carrying its run for the launch record; its preamble,
// folders and skills go in the thread config pocketd hands the chat, not in argv.
func TestACodexBotCarriesItsBotInTheThreadAtAsk(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Reviewer", Agent: "codex", Access: "full", Model: "gpt-5.5"})
	g, err := s.CreateGroup(botstore.Group{Name: "Crew", Folder: "groups/crew"}, []string{r.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	putSkill(t, b.State, r.ID, "review", "v1")
	if err := s.ApproveSkill(r.ID, "review", botstore.SkillSHA([]byte("v1")), 2); err != nil {
		t.Fatal(err)
	}
	sp, run := startOn(t, b, s, "codex", &bots.Bot{ID: r.ID}, "full")
	if sp.Access != "ask" || run.EffectiveMode != "ask" || sp.Model != "gpt-5.5" {
		t.Fatalf("access %q, run mode %q, model %q", sp.Access, run.EffectiveMode, sp.Model)
	}
	argv, f := Argv(sp, "", config.DefaultArgs("codex"), b)
	if f != nil {
		t.Fatal(f)
	}
	want := []string{"codex", "app-server", "-c", `sandbox_mode="read-only"`, "-c", `approval_policy="on-request"`, "-c", `model="gpt-5.5"`,
		state.Carry, "--access", "ask", "--model", "gpt-5.5", "--bot-run", run.ID}
	if !slices.Equal(argv, want) {
		t.Fatalf("argv %q, want %q", argv, want)
	}
	if l := state.Parse("codex", argv); l.Bot == nil || l.Bot.Run != run.ID || l.Access != "ask" {
		t.Fatalf("the launch record reads back as %+v", l)
	}

	l := &Launcher{Bots: b}
	l.botTerms.Store("t1", run.ID)
	cb := l.BotCodex("t1")
	preamble, err := os.ReadFile(preamblePath(b.State, run.ID))
	if err != nil {
		t.Fatal(err)
	}
	if cb.Instructions != string(preamble) || !strings.Contains(string(preamble), "Reviewer") {
		t.Fatalf("developer instructions %q", cb.Instructions)
	}
	roots := []string{botstore.BotDir(b.State, r.ID), botstore.GroupDir(b.State, g)}
	if got := cb.Config["sandbox_workspace_write.writable_roots"]; !slices.Equal(got.([]string), roots) {
		t.Fatalf("writable roots %q, want %q", got, roots)
	}
	if skills := filepath.Join(b.State, "bot-runs", run.ID, "plugin", "skills"); !slices.Equal(cb.Skills, []string{skills}) {
		t.Fatalf("skills %q, want %q", cb.Skills, skills)
	}
	if l.BotCodex("t-unknown") != nil {
		t.Fatal("a terminal that runs no bot got a bot")
	}
}

// While pocketd can't tell whether a terminal runs a bot, its Codex chat starts with no servers of the owner's.
func TestACodexChatWhoseRunCantBeReadGetsNoneOfTheOwnersServers(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	l := &Launcher{Bots: Bots{Store: botstore.Open(db, t.TempDir(), os.RemoveAll)}}
	if l.BotCodex("t1") != nil {
		t.Fatal("a terminal that runs no bot got a bot")
	}
	db.Close()
	if l.BotCodex("t1") == nil {
		t.Fatal("a terminal whose run can't be read was taken for one that runs no bot")
	}
}

// A bot runs only on a harness with an adapter, and on Codex only as a chat.
func TestABotIsRefusedOnAHarnessWithNoAdapter(t *testing.T) {
	sp := spec("pi", "ask", false)
	sp.Chat, sp.Bot = true, &bots.Bot{ID: "bot-1"}
	if _, f := Argv(sp, "", config.AgentArgs{}, teamBots); f == nil || f.Message != "Pi can't run bots yet" {
		t.Fatalf("pi: %v", f)
	}
	sp.Provider, sp.Chat = "codex", false
	if _, f := Argv(sp, "", config.DefaultArgs("codex"), teamBots); f == nil || f.Code != "invalid_spec" {
		t.Fatalf("codex outside the chat: %v", f)
	}
}

// A worker on another harness than its bot's keeps the model the launch asked for: the bot's names its own harness's.
func TestARunOffItsBotsHarnessTakesNoBotModel(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Lead", Access: "full", Model: "opus", Effort: "max"})
	sp, _ := startOn(t, b, s, "codex", &bots.Bot{ID: r.ID}, "full")
	if sp.Model != "" || sp.Effort != "" {
		t.Fatalf("a codex run of a claude bot got model %q effort %q", sp.Model, sp.Effort)
	}
}

// A resumed Codex bot keeps its own thread id and comes back at ask, whatever its run was started at.
func TestAResumedCodexBotKeepsItsThreadAtAsk(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Reviewer", Agent: "codex", Access: "full"})
	sp, run := startOn(t, b, s, "codex", &bots.Bot{ID: r.ID}, "full")
	saved := state.Terminal{TerminalID: "t1", Provider: "codex", Chat: true, KeepAccess: true, ConversationID: "thr-1",
		Launch: &state.Launch{Access: "full", Bot: sp.Bot}}
	argv, f := Resume(saved, config.DefaultArgs("codex"), b)
	if f != nil {
		t.Fatal(f)
	}
	if got := strings.Join(argv, " "); !strings.Contains(got, `sandbox_mode="read-only"`) || strings.Contains(got, run.SessionID) {
		t.Fatalf("resume argv %q", got)
	}
	if l := state.Parse("codex", argv); l.Bot == nil || l.Bot.Run != run.ID {
		t.Fatalf("the resumed launch record reads back as %+v", l)
	}
}

func TestABotsConnectorsGoToCodexAsItsServers(t *testing.T) {
	got := CodexServers(map[string]any{
		"linear": map[string]any{"type": "http", "url": "https://mcp.linear.app/mcp", "headers": map[string]string{"Authorization": "Bearer x"}},
		"files":  map[string]any{"command": "npx", "args": []string{"files"}},
	})
	linear := got["mcp_servers.linear"].(map[string]any)
	if linear["url"] != "https://mcp.linear.app/mcp" || linear["http_headers"] == nil || linear["headers"] != nil || linear["type"] != nil {
		t.Fatalf("linear = %v", linear)
	}
	if files := got["mcp_servers.files"].(map[string]any); files["command"] != "npx" {
		t.Fatalf("files = %v", files)
	}
}

// The providers list says which harnesses run bots and how the guard reaches each.
func TestOnlyHarnessesWithAnAdapterRunBots(t *testing.T) {
	for provider, want := range map[string]string{"claude": proto.GuardHook, "codex": proto.GuardAsk, "cursor": proto.GuardAsk, "pi": ""} {
		if got := botGuard(provider); got != want {
			t.Errorf("%s: %q, want %q", provider, got, want)
		}
	}
	if botAccess("codex", "full") != "ask" || botAccess("claude", "full") != "full" {
		t.Fatal("codex isn't capped at ask, or claude is")
	}
}

// A bot's chat on Codex can't be switched past ask mid-session, as no guard catches what it then runs unasked.
func TestABotOnCodexIsNotSwitchedPastAsk(t *testing.T) {
	a := agent.NewRegistry(hub.New()).Add("a1", "/w", "codex", nil)
	a.SetBot(&proto.Bot{ID: "bot-1", Name: "Reviewer"})
	if err := Switch(a, "", "", nil, "full"); err == nil || !strings.Contains(err.Error(), "runs at Ask") {
		t.Fatalf("switch to full = %v", err)
	}
}

func TestACPBotLaunchAndResumeCarryOneRunAtAsk(t *testing.T) {
	for _, p := range providers.All {
		if p.Transport != providers.ACP {
			continue
		}
		t.Run(p.ID, func(t *testing.T) {
			b, s := storeBots(t)
			bot := mustBot(t, s, botstore.Bot{Name: "Reviewer", Agent: p.ID, Access: "full"})
			sp, run := startOn(t, b, s, p.ID, &bots.Bot{ID: bot.ID}, "full")
			if sp.Access != "ask" || run.EffectiveMode != "ask" || botGuard(p.ID) != proto.GuardAsk || !botAdapters[p.ID].chatOnly() {
				t.Fatalf("access %s, run %s, guard %q", sp.Access, run.EffectiveMode, botGuard(p.ID))
			}
			if p.ID == "opencode" && !slices.Contains(b.launchEnv(p.ID, sp.Bot, "/work").Set, `OPENCODE_PERMISSION={"*":"ask"}`) {
				t.Fatal("OpenCode can run commands without asking")
			}
			cfg, err := b.ACP(sp.Bot)
			if err != nil || cfg.Dir == filepath.Dir(preamblePath(b.State, run.ID)) || !slices.Equal(cfg.Folders, []string{botstore.BotDir(b.State, bot.ID)}) {
				t.Fatalf("ACP run: %+v, %v", cfg, err)
			}
			args := config.DefaultArgs(p.ID)
			argv, f := Argv(sp, "", args, b)
			if f != nil {
				t.Fatal(f)
			}
			saved := state.Terminal{Provider: p.ID, Chat: true, KeepAccess: true, ConversationID: "session", Launch: &state.Launch{Access: "full", Bot: sp.Bot}}
			resumed, f := Resume(saved, args, b)
			if f != nil {
				t.Fatal(f)
			}
			for _, cmd := range [][]string{argv, resumed} {
				l := state.Parse(p.ID, cmd)
				if cmd[0] != p.Cmd() || l.Bot == nil || l.Bot.Run != run.ID || l.Access != "ask" || strings.Count(strings.Join(cmd, " "), state.Carry) != 1 {
					t.Fatalf("launch %q", cmd)
				}
			}
		})
	}
}
