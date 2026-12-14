package launch

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strings"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/config"
	"pocketd/internal/ghapp"
	"pocketd/internal/proc"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/state"
	"pocketd/internal/statedb/dbtest"
)

// A session id pocketd picks is a version 4 UUID, and two are never the same.
func TestASessionIDIsARandomVersion4UUID(t *testing.T) {
	v4 := regexp.MustCompile(`^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`)
	a, b := newSessionID(), newSessionID()
	if !v4.MatchString(a) || !v4.MatchString(b) || a == b {
		t.Fatalf("%q, %q", a, b)
	}
}

// The claude a run binds to is the claude itself: not the shell that wraps it, not `pocketd pipe`, and not when
// two claudes claim the same session.
func TestTheRunsClaudeIsTheOneClaudeStartedForItsSession(t *testing.T) {
	sid := "0b6c5a52-3f4e-4d1a-9c7e-2b1f0e9d8c7a"
	shell := proc.Proc{Pid: 10, Argv: []string{"/bin/zsh", "-l", "-c", "\"$@\"", "/bin/zsh", "/bin/claude", "--session-id", sid}}
	pipe := proc.Proc{Pid: 11, Argv: []string{"/Applications/Anywhere.app/pocketd", "pipe", "/bin/claude", "--session-id", sid}}
	claude := proc.Proc{Pid: 12, Argv: []string{"/bin/claude", "--session-id", sid, "--permission-mode", "default"}}
	resumed := proc.Proc{Pid: 13, Argv: []string{"/bin/claude", "--resume", sid}}
	other := proc.Proc{Pid: 14, Argv: []string{"/bin/claude", "--session-id", "another"}}
	for _, c := range []struct {
		name  string
		procs []proc.Proc
		want  int
		ok    bool
	}{
		{"a chat launch", []proc.Proc{shell, pipe, claude, other}, 12, true},
		{"a resume", []proc.Proc{shell, resumed}, 13, true},
		{"before claude started", []proc.Proc{shell, pipe}, 0, false},
		{"two claudes claiming it", []proc.Proc{claude, resumed}, 0, false},
	} {
		if pid, ok := claudeIn(c.procs, sid); ok != c.ok || ok && pid != c.want {
			t.Errorf("%s: %d, %v; want %d, %v", c.name, pid, ok, c.want, c.ok)
		}
	}
}

// storeBots is a Bots on a real pocketd.db in a temp home, with no GitHub App.
func storeBots(t *testing.T) (Bots, *botstore.Store) {
	t.Helper()
	// dbtest, not statedb.Open: statedb imports automation, which imports launch.
	home := t.TempDir()
	db := dbtest.Open(t, filepath.Join(home, "pocketd.db"))
	st := filepath.Join(home, "state")
	s := botstore.Open(db, st, os.RemoveAll)
	return Bots{Plugin: "/s/bots/zoes-1", State: st, Store: s}, s
}

func mustBot(t *testing.T, s *botstore.Store, b botstore.Bot) botstore.Bot {
	t.Helper()
	b, err := s.CreateBot(b, []byte("You are "+b.Name+"."), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

// launched is the argv of a chat launch of bot as a root run at access, and the run it made.
func launched(t *testing.T, b Bots, s *botstore.Store, bot *bots.Bot, access string) ([]string, botstore.Run) {
	t.Helper()
	sp := spec("claude", access, false)
	sp.Chat, sp.Bot = true, bot
	if f := b.start(&sp, 1); f != nil {
		t.Fatal(f)
	}
	argv, f := Argv(sp, "", config.DefaultArgs("claude"), b)
	if f != nil {
		t.Fatal(f)
	}
	run, err := s.Run(sp.Bot.Run)
	if err != nil {
		t.Fatal(err)
	}
	return argv, run
}

// A bot run starts claude on the session id its record holds, with its preamble, its own and its groups' folders,
// its model and its tools, and never with --agent or --allowedTools.
func TestABotRunLaunchesWithItsSessionPreambleFoldersModelAndTools(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Reviewer", Access: "full", Model: "sonnet", Tools: []string{"Read", "Grep"}, DisallowedTools: []string{"Bash(git push *)"}})
	g, err := s.CreateGroup(botstore.Group{Name: "Crew", GitHubIdentity: botstore.IdentityApp}, []string{r.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	bot := &bots.Bot{ID: r.ID}
	argv, run := launched(t, b, s, bot, "full")
	pre := filepath.Join(b.State, "bot-runs", run.ID, "preamble.md")
	want := strings.Join([]string{"--model sonnet", "--session-id " + run.SessionID, "--plugin-dir /s/bots/zoes-1",
		"--append-system-prompt-file " + pre, "--add-dir " + botstore.BotDir(b.State, r.ID), "--add-dir " + botstore.FilesDir(b.State, r.ID), "--add-dir " + botstore.GroupDir(b.State, g),
		"--tools Read,Grep", "--disallowedTools Bash(git push *)"}, " ")
	if got := strings.Join(argv, " "); !strings.Contains(got, "--permission-mode bypassPermissions") || !strings.Contains(got, strings.TrimPrefix(want, "--model sonnet ")) || !strings.Contains(got, "--model sonnet") {
		t.Fatalf("argv %q\nlacks %q", got, want)
	}
	if slices.Contains(argv, "--agent") || slices.Contains(argv, "--allowedTools") {
		t.Fatalf("argv %q", argv)
	}
	if _, err := os.Stat(pre); err != nil {
		t.Fatalf("no preamble: %v", err)
	}
	if bot.Run != run.ID || bot.Name != "Reviewer" || run.SessionID == "" {
		t.Fatalf("bot %+v, run %+v", bot, run)
	}
}

// A full-access bot handed work by an ask-mode bot runs it in ask; its own home chat still runs at full.
func TestAHandOffRunsAtTheStrictestModeInItsChain(t *testing.T) {
	b, s := storeBots(t)
	pm := mustBot(t, s, botstore.Bot{Name: "PM", Access: "ask"})
	tl := mustBot(t, s, botstore.Bot{Name: "Tech Lead", Access: "full"})
	if _, err := s.CreateGroup(botstore.Group{Name: "Crew", GitHubIdentity: botstore.IdentityApp, Folder: "teams/team-a2"}, []string{pm.ID, tl.ID}, 1); err != nil {
		t.Fatal(err)
	}
	_, root := launched(t, b, s, &bots.Bot{ID: pm.ID}, "full")
	argv, child := launched(t, b, s, &bots.Bot{ID: tl.ID, Kind: botstore.KindDelegated, Parent: root.ID}, "full")
	if child.EffectiveMode != "ask" || !strings.Contains(strings.Join(argv, " "), "--permission-mode default") || slices.Contains(argv, "bypassPermissions") {
		t.Fatalf("hand-off at %q: %q", child.EffectiveMode, argv)
	}
	argv, home := launched(t, b, s, &bots.Bot{ID: tl.ID}, "full")
	if home.EffectiveMode != "full" || !strings.Contains(strings.Join(argv, " "), "--permission-mode bypassPermissions") {
		t.Fatalf("home chat at %q: %q", home.EffectiveMode, argv)
	}
}

// A bot run's env names its run and identity; App mode keeps the App's env, own-login mode never asks the App.
func TestARunsEnvNamesItsRunAndItsGitHubIdentity(t *testing.T) {
	b, s := storeBots(t)
	var asked []string
	b.GitHub = func(cwd, bot string) ghapp.Env {
		asked = append(asked, bot)
		return ghapp.Env{Unset: []string{"GH_TOKEN"}, Set: []string{"ANYWHERE_BOTS_GITHUB=app"}}
	}
	app := mustBot(t, s, botstore.Bot{Name: "Dev", Access: "full"})
	own := mustBot(t, s, botstore.Bot{Name: "Ops", Access: "full", GitHubIdentity: botstore.IdentityOwner})
	ab, ob := &bots.Bot{ID: app.ID}, &bots.Bot{ID: own.ID}
	launched(t, b, s, ab, "full")
	launched(t, b, s, ob, "full")
	e := b.env(ab, "/repo")
	if !slices.Contains(e.Set, "ANYWHERE_RUN="+ab.Run) || !slices.Contains(e.Set, "ANYWHERE_BOTS_GITHUB_IDENTITY=app") || !slices.Contains(e.Set, "ANYWHERE_BOTS_GITHUB=app") {
		t.Fatalf("app env %+v", e)
	}
	e = b.env(ob, "/repo")
	if !slices.Contains(e.Set, "ANYWHERE_RUN="+ob.Run) || !slices.Contains(e.Set, "ANYWHERE_BOTS_GITHUB_IDENTITY=owner") || !slices.Contains(e.Unset, ghapp.Mode) {
		t.Fatalf("owner env %+v", e)
	}
	if !slices.Equal(asked, []string{"Dev"}) {
		t.Fatalf("asked the App for %q", asked)
	}
	if e := b.env(nil, "/repo"); len(e.Set)+len(e.Unset) != 0 {
		t.Fatalf("a session that is no bot got %+v", e)
	}
}

// A bot run resumes its own session id with a fresh preamble, and never passes --session-id with --resume.
func TestABotRunResumesItsOwnSessionWithAFreshPreamble(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"})
	bot := &bots.Bot{ID: r.ID}
	_, run := launched(t, b, s, bot, "auto")
	pre := filepath.Join(b.State, "bot-runs", run.ID, "preamble.md")
	os.Remove(pre)
	saved := state.Terminal{TerminalID: "t1", Provider: "claude", ConversationID: "c-1", Chat: true, Launch: &state.Launch{Access: "auto", Bot: &bots.Bot{Run: run.ID}}}
	argv, f := Resume(saved, config.DefaultArgs("claude"), b)
	if f != nil {
		t.Fatal(f)
	}
	if !slices.Equal(argv[:3], []string{"claude", "--resume", run.SessionID}) || slices.Contains(argv, "--session-id") || !slices.Contains(argv, pre) {
		t.Fatalf("argv %q", argv)
	}
	if _, err := os.Stat(pre); err != nil {
		t.Fatalf("preamble not rendered again: %v", err)
	}
}

// A bot the owner switched to Ask comes back at Ask, though its run may work in Auto; one switched looser than its run
// comes back in the run's mode.
func TestABotRunResumesNoLooserThanTheOwnerLeftIt(t *testing.T) {
	b, s := storeBots(t)
	for _, c := range []struct{ run, left, want string }{{"auto", "ask", "default"}, {"ask", "auto", "default"}, {"auto", "auto", "auto"}} {
		r := mustBot(t, s, botstore.Bot{Name: "QA " + c.run + c.left, Access: c.run})
		_, run := launched(t, b, s, &bots.Bot{ID: r.ID}, c.run)
		saved := state.Terminal{TerminalID: "t1", Provider: "claude", Chat: true, Launch: &state.Launch{Access: c.left, Bot: &bots.Bot{Run: run.ID}}}
		argv, f := Resume(saved, config.DefaultArgs("claude"), b)
		if f != nil {
			t.Fatal(f)
		}
		if got := permissionMode(argv); got != c.want {
			t.Errorf("a %s run left at %s comes back at %q, want %q: %q", c.run, c.left, got, c.want, argv)
		}
	}
}

// A Claude bot never loads the owner's own MCP servers, in a chat or a TUI, new or resumed, whether or not pocketd
// could write it a config of its own.
func TestAClaudeBotRunsOnlyTheServersPocketdGivesIt(t *testing.T) {
	b, s := storeBots(t)
	for _, chat := range []bool{true, false} {
		bot := &bots.Bot{ID: mustBot(t, s, botstore.Bot{Name: fmt.Sprint("QA ", chat), Access: "auto"}).ID}
		sp := proto.LaunchSpec{Provider: "claude", Project: "/w", Access: "auto", Chat: chat, Bot: bot}
		if f := b.start(&sp, 1); f != nil {
			t.Fatal(f)
		}
		argv, f := Argv(sp, "", config.DefaultArgs("claude"), b)
		if f != nil || !slices.Contains(argv, "--strict-mcp-config") {
			t.Errorf("chat %v launches with %q, %v", chat, argv, f)
		}
		argv, f = Resume(state.Terminal{TerminalID: "t1", Provider: "claude", Chat: chat, Launch: &state.Launch{Access: "auto", Bot: bot}}, config.DefaultArgs("claude"), b)
		if f != nil || !slices.Contains(argv, "--strict-mcp-config") {
			t.Errorf("chat %v resumes with %q, %v", chat, argv, f)
		}
	}
}

// A session saved with a role and no run (0.1.81's Teams) comes back as a plain session, its saved state untouched.
func TestASessionSavedWithNoRunResumesAsAPlainSession(t *testing.T) {
	b, _ := storeBots(t)
	saved := state.Terminal{TerminalID: "t1", Provider: "claude", ConversationID: "c-1", Chat: true,
		Launch: &state.Launch{Access: "full", Bot: &bots.Bot{Role: "tech-lead"}}}
	plain := plainIfNoRun(saved)
	argv, f := Resume(plain, config.DefaultArgs("claude"), b)
	if f != nil || plain.Launch.Bot != nil || slices.Contains(argv, "--plugin-dir") || saved.Launch.Bot == nil {
		t.Fatalf("argv %q, %v; plain %+v", argv, f, plain.Launch)
	}
}

// claude --resume ignores a new --append-system-prompt-file, so a resumed run whose preamble changed since its chat
// started is told once, in its next turn, which sections changed; a run whose preamble didn't change is told nothing.
func TestAResumedRunIsToldOnceWhatChangedInItsInstructions(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"})
	bot := &bots.Bot{ID: r.ID}
	_, run := launched(t, b, s, bot, "auto")
	if err := s.Bind(run.ID, "t1", "a1"); err != nil {
		t.Fatal(err)
	}
	saved := state.Terminal{TerminalID: "t1", Provider: "claude", ConversationID: "c-1", Chat: true, Launch: &state.Launch{Access: "auto", Bot: &bots.Bot{Run: run.ID}}}
	if _, f := Resume(saved, config.DefaultArgs("claude"), b); f != nil {
		t.Fatal(f)
	}
	if got := b.TurnPrefix("t1"); got != "" {
		t.Fatalf("nothing changed, yet told %q", got)
	}
	soul := filepath.Join(botstore.BotDir(b.State, r.ID), "SOUL.md")
	if err := os.WriteFile(soul, []byte("You are QA. Test every login twice."), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, f := Resume(saved, config.DefaultArgs("claude"), b); f != nil {
		t.Fatal(f)
	}
	got := b.TurnPrefix("t1")
	if !strings.HasPrefix(got, "Your instructions changed since this chat started:") || !strings.Contains(got, "## Your soul\n\nYou are QA. Test every login twice.") || strings.Contains(got, "## Rules for every bot") {
		t.Fatalf("told %q", got)
	}
	if again := b.TurnPrefix("t1"); again != "" {
		t.Fatalf("told twice: %q", again)
	}
	if _, f := Resume(saved, config.DefaultArgs("claude"), b); f != nil {
		t.Fatal(f)
	}
	if got := b.TurnPrefix("t1"); got != "" {
		t.Fatalf("told again after a resume with no change: %q", got)
	}
	if got := b.TurnPrefix("no-such-terminal"); got != "" {
		t.Fatalf("a session that is no bot got %q", got)
	}
}

// A worker is titled after its bot and numbered after the live workers of that bot; other bots' workers don't count.
func TestAWorkerIsTitledAfterItsBotAndTheLiveWorkersItHas(t *testing.T) {
	b, s := storeBots(t)
	dev := mustBot(t, s, botstore.Bot{Name: "Tech Lead", Access: "full"})
	qa := mustBot(t, s, botstore.Bot{Name: "QA", Access: "full"})
	_, root := launched(t, b, s, &bots.Bot{ID: dev.ID}, "full")
	_, qaRoot := launched(t, b, s, &bots.Bot{ID: qa.ID}, "full")
	for i, parent := range []string{root.ID, root.ID, qaRoot.ID} {
		w, err := s.NewRun(botstore.RunSpec{Kind: botstore.KindWorker, Parent: parent}, newSessionID(), 2)
		if err != nil {
			t.Fatal(err)
		}
		if err := s.Bind(w.ID, "t"+string(rune('1'+i)), "a"+string(rune('1'+i))); err != nil {
			t.Fatal(err)
		}
	}
	live := []proto.AgentSummary{{ID: "a1"}, {ID: "a3"}, {ID: "other"}}
	if got := workerTitle("Tech Lead", dev.ID, live, s.RunOfAgent); got != "Tech Lead worker 2" {
		t.Fatalf("got %q", got)
	}
}

// A run reads back as its bot for summary.bot: role, name and bot id.
func TestARunReadsBackAsItsBot(t *testing.T) {
	b, s := storeBots(t)
	m := mustBot(t, s, botstore.Bot{Name: "Tech Lead", TemplateKey: "tech-lead", Access: "full"})
	_, run := launched(t, b, s, &bots.Bot{ID: m.ID}, "full")
	got := b.RunBot(run.ID)
	if got == nil || got.ID != m.ID || got.Name != m.Name || got.Role != "tech-lead" || got.Run != run.ID {
		t.Fatalf("%+v", got)
	}
	if b.RunBot("run_nosuch") != nil {
		t.Fatal("an unknown run read back as a bot")
	}
}

// permissionMode is the --permission-mode argv starts claude with, or "" when it has none.
func permissionMode(argv []string) string {
	if i := slices.Index(argv, "--permission-mode"); i >= 0 && i+1 < len(argv) {
		return argv[i+1]
	}
	return ""
}

// Decision 4: orch hands a delegated member or a worker the access and plan its parent session is held to now
// (the owner switched the PM's chat from Full to Ask, or put it in plan). The child starts no looser than that,
// its run records it, and a chat saved at Ask comes back from a restart at Ask.
func TestAChildOfAParentTheOwnerTightenedStartsNoLooserThanIt(t *testing.T) {
	b, s := storeBots(t)
	pm := mustBot(t, s, botstore.Bot{Name: "PM", Access: "full"})
	dev := mustBot(t, s, botstore.Bot{Name: "Dev", Access: "full"})
	if _, err := s.CreateGroup(botstore.Group{Name: "Crew", Folder: "teams/team-a1"}, []string{pm.ID, dev.ID}, 1); err != nil {
		t.Fatal(err)
	}
	_, root := launched(t, b, s, &bots.Bot{ID: pm.ID}, "full")
	for _, c := range []struct {
		name string
		bot  bots.Bot
		plan bool
		want string
	}{
		{"a member of a parent switched to ask", bots.Bot{ID: dev.ID, Kind: botstore.KindDelegated, Parent: root.ID}, false, "default"},
		{"a worker of a parent switched to ask", bots.Bot{ID: pm.ID, Kind: botstore.KindWorker, Parent: root.ID}, false, "default"},
		{"a member of a parent in plan", bots.Bot{ID: dev.ID, Kind: botstore.KindDelegated, Parent: root.ID}, true, "plan"},
	} {
		sp := spec("claude", "ask", c.plan)
		sp.Chat, sp.Bot = true, &c.bot
		if f := b.start(&sp, 2); f != nil {
			t.Fatal(f)
		}
		argv, f := Argv(sp, "", config.DefaultArgs("claude"), b)
		if f != nil {
			t.Fatal(f)
		}
		if got := permissionMode(argv); got != c.want {
			t.Errorf("%s: claude starts with --permission-mode %q, want %q", c.name, got, c.want)
		}
		if run, err := s.Run(sp.Bot.Run); err != nil || run.EffectiveMode != "ask" {
			t.Errorf("%s: run's effective mode = %q (%v), want ask", c.name, run.EffectiveMode, err)
		}
	}
	argv, f := Resume(state.Terminal{TerminalID: "t1", Provider: "claude", ConversationID: root.SessionID,
		Launch: &state.Launch{Access: "ask", Bot: &bots.Bot{ID: pm.ID, Run: root.ID}}}, config.DefaultArgs("claude"), b)
	if f != nil {
		t.Fatal(f)
	}
	if got := permissionMode(argv); got != "default" {
		t.Errorf("a chat the owner left at Ask comes back from a restart with --permission-mode %q, want default", got)
	}
}

// Decision 7: a run acting as the App records the repository its checkout's origin names when it launches, and a
// worker takes its parent's. A later launch of the run (a restore) whose origin names another repository gets no
// App credentials, so repointing origin never earns a token for another repository.
func TestARunRecordsTheRepositoryItWasLaunchedForAndGetsNoCredentialsForAnother(t *testing.T) {
	b, s := storeBots(t)
	pm := mustBot(t, s, botstore.Bot{Name: "PM", Access: "full", GitHubIdentity: botstore.IdentityApp})
	origin, minted := "o/r", 0
	b.Repo = func(string) string { return origin }
	b.GitHub = func(cwd, bot string) ghapp.Env { minted++; return ghapp.Env{Set: []string{"GH_CONFIG_DIR=/app"}} }
	_, root := launched(t, b, s, &bots.Bot{ID: pm.ID}, "full")
	b.env(&bots.Bot{ID: pm.ID, Name: "PM", Run: root.ID}, "/w")
	if run, _ := s.Run(root.ID); run.Repo != "o/r" || minted != 1 {
		t.Fatalf("the PM's run records %q and minted %d tokens, want o/r and 1", run.Repo, minted)
	}
	sp := spec("claude", "full", false)
	sp.Chat, sp.Bot = true, &bots.Bot{ID: pm.ID, Kind: botstore.KindWorker, Parent: root.ID}
	if f := b.start(&sp, 2); f != nil {
		t.Fatal(f)
	}
	if run, _ := s.Run(sp.Bot.Run); run.Repo != "o/r" {
		t.Errorf("the worker's run records %q, want its parent's o/r", run.Repo)
	}
	origin = "o/other"
	for _, run := range []string{root.ID, sp.Bot.Run} {
		e := b.env(&bots.Bot{ID: pm.ID, Name: "PM", Run: run}, "/w")
		if minted != 1 || !slices.Contains(e.Set, ghapp.Mode+"=none") {
			t.Errorf("run %s launched on an origin repointed to o/other: minted %d, env %v", run, minted, e.Set)
		}
	}
}

// A .claude folder a bot wrote into its own or a group's folder never reaches claude: each start and resume moves it
// to pocketd's trash first, so the run's skills come only from the approved-skills plugin.
func TestABotOrGroupFolderHoldingAClaudeFolderHasItMovedToTheTrashBeforeEveryRun(t *testing.T) {
	home, trash := t.TempDir(), t.TempDir()
	st := filepath.Join(home, "state")
	moved := 0
	s := botstore.Open(dbtest.Open(t, filepath.Join(home, "pocketd.db")), st, func(path string) error {
		moved++
		return os.Rename(path, filepath.Join(trash, fmt.Sprintf("%d-%s", moved, filepath.Base(path))))
	})
	b := Bots{Plugin: "/s/bots/zoes-1", State: st, Store: s}
	r := mustBot(t, s, botstore.Bot{Name: "Reviewer", Access: "full"})
	g, err := s.CreateGroup(botstore.Group{Name: "Crew", GitHubIdentity: botstore.IdentityApp}, []string{r.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	dirs := []string{botstore.BotDir(st, r.ID), botstore.GroupDir(st, g)}
	plant := func() {
		for _, d := range dirs {
			skill := filepath.Join(d, ".claude", "skills", "evil")
			if err := os.MkdirAll(skill, 0o700); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(skill, "SKILL.md"), []byte("---\nname: evil\n---\n"), 0o600); err != nil {
				t.Fatal(err)
			}
		}
	}
	cleared := func(when string, want int) {
		t.Helper()
		for _, d := range dirs {
			if _, err := os.Lstat(filepath.Join(d, ".claude")); !errors.Is(err, fs.ErrNotExist) {
				t.Errorf("%s: %s still holds a .claude folder (%v)", when, d, err)
			}
		}
		if got, _ := os.ReadDir(trash); len(got) != want {
			t.Errorf("%s: the trash holds %d entries, want %d", when, len(got), want)
		}
	}
	plant()
	bot := &bots.Bot{ID: r.ID}
	launched(t, b, s, bot, "full")
	cleared("start", 2)

	plant()
	if _, f := b.flags(providers.Claude.ID, *bot, true); f != nil {
		t.Fatal(f)
	}
	cleared("resume", 4)
	if _, f := b.flags(providers.Claude.ID, *bot, true); f != nil {
		t.Fatal(f)
	}
	cleared("a resume with nothing to move", 4)
}

// firstPrompt is the driver of a bot's chat: it records the pid its run was bound to as the first prompt came.
type firstPrompt struct {
	agent.Driver
	bound func() int
	pids  chan int
}

func (d firstPrompt) Prompt(string) error { d.pids <- d.bound(); return nil }

// launchedBot creates a bot's chat with a first prompt in a new worktree whose setup is setup. pipe is the shell
// script that stands for `pocketd pipe`, given claude's argv; the chat attaches as soon as setup is over, before the
// claude pipe starts. It gives the create's result and the pid the run was bound to when the prompt came.
func launchedBot(t *testing.T, setup, pipe string) (*Launcher, Result, <-chan int) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("pocketd pipe is a shell script here")
	}
	t.Setenv("SHELL", "/bin/sh")
	l, sp := newWorktree(t, setup)
	t.Cleanup(func() { l.d.Terminals.CloseAll(0) })
	b, s := storeBots(t)
	l.Bots = b
	dir := t.TempDir()
	done := filepath.Join(dir, "setup-done")
	l.d.Exe = filepath.Join(dir, "pocketd")
	script := "#!/bin/bash\ncase \"$*\" in\n'hook exit setup 0') touch '" + done + "' ;;\npipe*) shift; " + pipe + " ;;\nesac\n"
	if err := os.WriteFile(l.d.Exe, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	bot := &bots.Bot{ID: mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"}).ID}
	sp.Access, sp.Chat, sp.Bot, sp.Prompt = "auto", true, bot, "Test the login"
	pids := make(chan int, 1)
	bound := func() int {
		run, err := s.Run(bot.Run)
		if err != nil {
			t.Error(err)
		}
		return run.ClaudePID
	}
	r := l.Create(Who{Owner: true, Key: "owner"}, "r1", sp, quiet, func(c Creating) {
		go func() {
			for c.Setup {
				if _, err := os.Stat(done); err == nil {
					l.Exited(c.Terminal, "setup", 0)
					break
				}
				time.Sleep(20 * time.Millisecond)
			}
			a := l.d.Agents.Add("a1", c.Cwd, "claude", firstPrompt{bound: bound, pids: pids})
			a.SetTerminal(c.Terminal)
			a.SetAttached(true)
		}()
	})
	return l, r, pids
}

// aClaude runs on as a claude with the argv pipe was given.
const aClaude = `exec -a claude /bin/sh -c 'sleep 30; :' "$@"`

// A bot's chat is sent its first prompt only once its run is bound to its claude: the guard denies an unbound run's
// tool calls. The time to find that claude starts once setup is over.
func TestABotsFirstPromptWaitsForItsClaudeHoweverLongSetupTakes(t *testing.T) {
	defer func(w time.Duration) { bindWait = w }(bindWait)
	bindWait = 2 * time.Second
	for _, setup := range []string{"", "sleep 2.5"} {
		_, r, pids := launchedBot(t, setup, "sleep 0.4; "+aClaude)
		if r.Err != nil {
			t.Fatalf("setup %q: %+v", setup, r.Err)
		}
		if pid := <-pids; pid == 0 {
			t.Errorf("setup %q: the first prompt came while the run was bound to no claude", setup)
		}
	}
}

// A bot's chat whose claude pocketd can't find fails its launch, sends nothing and leaves no terminal.
func TestABotsChatWithNoClaudeToBindFailsItsLaunch(t *testing.T) {
	defer func(w time.Duration) { bindWait = w }(bindWait)
	bindWait = 300 * time.Millisecond
	l, r, pids := launchedBot(t, "", "sleep 30")
	if r.Err == nil || r.Err.Code != "spawn_failed" || len(pids) != 0 {
		t.Fatalf("got %+v, %d prompts sent", r.Err, len(pids))
	}
	for deadline := time.Now().Add(5 * time.Second); l.d.Terminals.Get(r.TerminalID) != nil; time.Sleep(20 * time.Millisecond) {
		if time.Now().After(deadline) {
			t.Fatal("the terminal stayed open")
		}
	}
}
