package launch

import (
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/config"
	"pocketd/internal/ghapp"
	"pocketd/internal/state"
)

func resumeOf(t state.Terminal) ([]string, *Failure) {
	return Resume(t, config.DefaultArgs(t.Provider), Bots{})
}

func saved(provider string, l state.Launch) state.Terminal {
	return state.Terminal{Provider: provider, ConversationID: "c-1", Launch: &l}
}

func TestResumeBringsBackTheSavedAccessPlanModelAndEffort(t *testing.T) {
	for _, c := range []struct {
		t    state.Terminal
		want string
	}{
		{saved("claude", state.Launch{Access: "settings"}), "claude --resume c-1"},
		{saved("claude", state.Launch{Access: "settings", Plan: true}), "claude --resume c-1 --permission-mode plan"},
		{saved("claude", state.Launch{Access: "ask"}), "claude --resume c-1 --permission-mode default"},
		{saved("claude", state.Launch{Access: "edits"}), "claude --resume c-1 --permission-mode acceptEdits"},
		{saved("claude", state.Launch{Access: "auto"}), "claude --resume c-1 --permission-mode auto"},
		{saved("claude", state.Launch{Access: "edits", Plan: true, Model: "opus", Effort: "high"}), "claude --resume c-1 --permission-mode plan --model opus --effort high"},
		{saved("codex", state.Launch{Access: "settings", Model: "gpt-5.5"}), "codex resume c-1 -m gpt-5.5"},
		{saved("codex", state.Launch{Access: "ask"}), "codex resume c-1 -s read-only -a on-request"},
		{saved("codex", state.Launch{Access: "edits", Model: "gpt-5.5", Effort: "high"}), `codex resume c-1 -s workspace-write -a on-request -m gpt-5.5 -c model_reasoning_effort="high"`},
		{saved("codex", state.Launch{Access: "auto"}), "codex resume c-1 --approve-for-me"},
		{state.Terminal{Provider: "claude", ConversationID: "c-1"}, "claude --resume c-1 --permission-mode default"},
	} {
		argv, f := resumeOf(c.t)
		if f != nil || strings.Join(argv, " ") != c.want {
			t.Errorf("Resume(%+v) = %q, %v; want %q", c.t, argv, f, c.want)
		}
	}
}

func TestFullResumesAsAsk(t *testing.T) {
	for provider, want := range map[string]string{"claude": "default", "codex": "read-only"} {
		argv, _ := resumeOf(saved(provider, state.Launch{Access: "full"}))
		if !slices.Contains(argv, want) || slices.Contains(argv, "--dangerously-skip-permissions") || slices.Contains(argv, "danger-full-access") {
			t.Errorf("%s full resumes as %q", provider, argv)
		}
	}
}

func TestAMoveToAnotherAccountKeepsFullAccess(t *testing.T) {
	for _, c := range []struct {
		t    state.Terminal
		want string
	}{
		{state.Terminal{Provider: "claude", ConversationID: "c-1", Launch: &state.Launch{Access: "full"}, KeepAccess: true}, "claude --resume c-1 --allow-dangerously-skip-permissions --permission-mode bypassPermissions"},
		{state.Terminal{Provider: "codex", ConversationID: "c-1", Launch: &state.Launch{Access: "full"}, KeepAccess: true}, "codex resume c-1 -s danger-full-access -a never"},
		{state.Terminal{Provider: "codex", ConversationID: "c-1", Launch: &state.Launch{Access: "full"}, KeepAccess: true, Chat: true}, `codex app-server -c sandbox_mode="danger-full-access" -c approval_policy="never"`},
	} {
		argv, f := resumeOf(c.t)
		if f != nil || strings.Join(argv, " ") != c.want {
			t.Errorf("Resume(%+v) = %q, %v; want %q", c.t, argv, f, c.want)
		}
	}
	argv, _ := resumeOf(state.Terminal{Provider: "claude", ConversationID: "c-1", Launch: &state.Launch{Access: "full"}, KeepAccess: true, Chat: true})
	if !slices.Contains(argv, "bypassPermissions") || strings.Count(strings.Join(argv, " "), allowBypass) != 1 {
		t.Errorf("chat: %q", argv)
	}
}

func TestCodexResumeCarriesNoEffortThatIsntAWord(t *testing.T) {
	argv, _ := resumeOf(saved("codex", state.Launch{Access: "edits", Model: "m", Effort: `high" sandbox_mode="danger-full-access`}))
	if slices.Contains(argv, "-c") || slices.Contains(argv, "--config") {
		t.Fatalf("argv = %q", argv)
	}
}

func TestResumeRejectsHerdrBreaches(t *testing.T) {
	bad := []state.Terminal{
		{Provider: "claude", ConversationID: "c'1"},
		{Provider: "claude", ConversationID: ""},
		{Provider: "claude", ConversationID: strings.Repeat("a", 129)},
		{Provider: "gemini", ConversationID: "c-1"},
		saved("claude", state.Launch{Access: "ask", Model: "opus\n"}),
		saved("claude", state.Launch{Access: "ask", Model: "o'pus"}),
		saved("claude", state.Launch{Access: "ask", Model: strings.Repeat("m", 9000)}),
	}
	for _, s := range bad {
		if _, f := resumeOf(s); f == nil || f.Code != "invalid_resume_argv" {
			t.Errorf("Resume(%q) = %v", s.ConversationID, f)
		}
	}
	for _, argv := range [][]string{nil, {"/bin/claude"}, slices.Repeat([]string{"x"}, 65)} {
		if f := ValidResume(argv); f == nil || f.Code != "invalid_resume_argv" {
			t.Errorf("ValidResume(%d args) = %v", len(argv), f)
		}
	}
}

func TestParseReadsBackTheResumeArgv(t *testing.T) {
	for _, l := range []state.Launch{{Access: "ask"}, {Access: "edits", Model: "opus", Effort: "high"}, {Access: "auto"}, {Access: "ask", Plan: true}} {
		argv, _ := resumeOf(saved("claude", l))
		if got := state.Parse("claude", argv); !reflect.DeepEqual(got, l) {
			t.Errorf("claude %+v reads back as %+v", l, got)
		}
	}
	for _, l := range []state.Launch{{Access: "ask"}, {Access: "edits", Model: "gpt-5.5", Effort: "high"}, {Access: "auto"}} {
		argv, _ := resumeOf(saved("codex", l))
		if got := state.Parse("codex", argv); !reflect.DeepEqual(got, l) {
			t.Errorf("codex %+v reads back as %+v", l, got)
		}
	}
}

func TestAMissingBinaryIsNotAccepted(t *testing.T) {
	dir := t.TempDir()
	onPath := func(p string) (string, bool) {
		path, err := resolve(p, []string{"PATH=" + dir, "SHELL=/bin/sh"})
		return path, err == nil
	}
	if _, _, reason := resumeCmd(saved("claude", state.Launch{Access: "ask"}), config.DefaultArgs("claude"), Bots{}, "/bin/zsh", "/pd", nil, nil, onPath); reason != "resume_not_accepted" {
		t.Fatalf("reason = %q", reason)
	}
	program(t, filepath.Join(dir, "claude"), "", "")
	cmd, args, reason := resumeCmd(saved("claude", state.Launch{Access: "ask"}), config.DefaultArgs("claude"), Bots{}, "/bin/zsh", "/pd", nil, nil, onPath)
	if reason != "" || cmd != "/bin/zsh" || !slices.Contains(args, "--resume") {
		t.Fatalf("resumeCmd = %q %q %q", cmd, args, reason)
	}
}

func TestAResumeRunsTheProvidersConfiguredCommand(t *testing.T) {
	custom := func(string) (string, bool) { return "/opt/tools/my-claude", true }
	_, args, reason := resumeCmd(saved("claude", state.Launch{Access: "ask"}), config.DefaultArgs("claude"), Bots{}, "/bin/zsh", "/pd", nil, nil, custom)
	if reason != "" || !slices.Contains(args, "/opt/tools/my-claude") || slices.Contains(args, "claude") {
		t.Fatalf("resumeCmd = %q %q", args, reason)
	}
}

func TestAChatClaudeResumesForTheChatBehindAPipe(t *testing.T) {
	s := saved("claude", state.Launch{Access: "ask", Model: "opus"})
	s.Chat = true
	found := func(string) (string, bool) { return "/bin/claude", true }
	_, args, reason := resumeCmd(s, config.DefaultArgs("claude"), Bots{}, "/bin/zsh", "/pd", nil, nil, found)
	want := "/pd pipe /bin/claude --resume c-1 --permission-mode default --model opus -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio --allow-dangerously-skip-permissions"
	if reason != "" || !strings.Contains(strings.Join(args, " "), want) {
		t.Fatalf("resumeCmd = %q %q", args, reason)
	}
}

func TestAClaudeChatResumedFromFullStartsAtAskYetCanSwitchToFull(t *testing.T) {
	s := saved("claude", state.Launch{Access: "full"})
	s.Chat = true
	argv, _ := resumeOf(s)
	if !slices.Contains(argv, "default") || slices.Contains(argv, "bypassPermissions") || slices.Contains(argv, "--dangerously-skip-permissions") || !slices.Contains(argv, "--allow-dangerously-skip-permissions") {
		t.Fatalf("got %q", argv)
	}
}

func TestAChatCodexResumesAsAnAppServerAtAskWhenItWasFull(t *testing.T) {
	s := saved("codex", state.Launch{Access: "full", Model: "gpt-6-luna", Effort: "low"})
	s.Chat = true
	argv, f := resumeOf(s)
	want := `codex app-server -c sandbox_mode="read-only" -c approval_policy="on-request" -c model="gpt-6-luna" -c model_reasoning_effort="low"`
	if f != nil || strings.Join(argv, " ") != want {
		t.Fatalf("got %q %v", argv, f)
	}
}

func TestResumeUsesTheResumeArgsAndRefusesWithoutThem(t *testing.T) {
	argv, f := Resume(saved("claude", state.Launch{Access: "settings"}), config.AgentArgs{Resume: []string{"-r"}}, Bots{})
	if f != nil || strings.Join(argv, " ") != "claude -r c-1" {
		t.Fatalf("got %q %v", argv, f)
	}
	if _, f := Resume(saved("claude", state.Launch{Access: "ask"}), config.AgentArgs{}, Bots{}); f == nil || f.Code != "resume_not_accepted" {
		t.Fatalf("no resume args: %v", f)
	}
}

func TestABotResumesAsTheSameBotInItsTeam(t *testing.T) {
	bot := &bots.Bot{Role: bots.TechLead, Team: "team-a1"}
	s := state.Terminal{Provider: "claude", ConversationID: "c-1", Chat: true, Launch: &state.Launch{Access: "auto", Bot: bot}}
	b := Bots{Plugin: "/s/bots/software-house-1", Teams: filepath.Join("/s", bots.TeamsDir)}
	argv, f := Resume(s, config.DefaultArgs("claude"), b)
	if f != nil {
		t.Fatal(f)
	}
	dir := filepath.Join("/s", bots.TeamsDir, "team-a1")
	want := slices.Concat([]string{"claude", "--resume", "c-1", "--permission-mode", "auto"}, chatFlags,
		[]string{"--plugin-dir", "/s/bots/software-house-1", "--agent", "software-house:tech-lead", "--add-dir", dir, "--append-system-prompt", bots.TeamPrompt("team-a1", dir)})
	if !slices.Equal(argv, want) {
		t.Fatalf("got  %q\nwant %q", argv, want)
	}
	if got := state.Parse("claude", argv); !reflect.DeepEqual(got, *s.Launch) {
		t.Fatalf("reads back as %+v", got)
	}
	if _, f := Resume(s, config.DefaultArgs("claude"), Bots{}); f == nil || f.Code != "invalid_resume_argv" {
		t.Fatalf("resumed a bot without the plugin: %v", f)
	}
}

// appBots runs every Bot as a GitHub App, recording the folder it was asked about.
func appBots(asked *[]string) Bots {
	return Bots{Plugin: "/s/bots/software-house-1", Teams: filepath.Join("/s", bots.TeamsDir), GitHub: func(cwd, role string) ghapp.Env {
		*asked = append(*asked, cwd)
		return ghapp.AppEnv("/s/bots-github/app-42", "!'/pd' git-credential", "/s/bots-github/42", ghapp.Bot{Slug: "crew", ID: 7})
	}}
}

func botResume(b Bots, bot *bots.Bot) []string {
	s := state.Terminal{Provider: "claude", ConversationID: "c-1", LaunchDir: "/repo", Launch: &state.Launch{Access: "auto", Bot: bot}}
	found := func(string) (string, bool) { return "/bin/claude", true }
	_, args, _ := resumeCmd(s, config.DefaultArgs("claude"), b, "/bin/zsh", "/pd", nil, nil, found)
	return args
}

func TestABotResumesInTheGitHubAppsEnv(t *testing.T) {
	var asked []string
	script := botResume(appBots(&asked), &bots.Bot{Role: bots.Dev, Team: "team-a1"})[2]
	for _, want := range []string{
		"unset GH_TOKEN GITHUB_TOKEN",
		"export ANYWHERE_BOTS_GITHUB='app'\n",
		"export GIT_CONFIG_COUNT='5'\n",
		"export GIT_CONFIG_KEY_1='credential.https://github.com.helper'\nexport GIT_CONFIG_VALUE_1='!'\\''/pd'\\'' git-credential'\n",
		"export GIT_AUTHOR_NAME='crew[bot]'\n",
		"export GH_CONFIG_DIR='/s/bots-github/42'\n",
	} {
		if !strings.Contains(script, want) {
			t.Errorf("script lacks %q:\n%s", want, script)
		}
	}
	if !slices.Equal(asked, []string{"/repo"}) {
		t.Errorf("asked about %q, want the session's folder", asked)
	}
}

func TestABotWithNoGitHubIdentityOfPocketdsGetsNoCredentialsAndSaysWhy(t *testing.T) {
	b := appBots(new([]string))
	b.GitHub = nil
	script := botResume(b, &bots.Bot{Role: bots.Dev, Team: "team-a1"})[2]
	for _, want := range []string{
		"unset GH_TOKEN GITHUB_TOKEN",
		"export ANYWHERE_BOTS_GITHUB='none'\n",
		"export ANYWHERE_BOTS_GITHUB_WHY='pocketd couldn'",
		"export GIT_CONFIG_GLOBAL='/dev/null'\n",
		"export GH_CONFIG_DIR='/dev/null'\n",
		"export GIT_AUTHOR_NAME='Dev (Zoes Software house)'\n",
	} {
		if !strings.Contains(script, want) {
			t.Errorf("script lacks %q:\n%s", want, script)
		}
	}
}

func TestASessionThatIsNoBotResumesExactlyAsBefore(t *testing.T) {
	var asked []string
	s := saved("claude", state.Launch{Access: "ask"})
	found := func(string) (string, bool) { return "/bin/claude", true }
	_, with, _ := resumeCmd(s, config.DefaultArgs("claude"), appBots(&asked), "/bin/zsh", "/pd", nil, nil, found)
	_, without, _ := resumeCmd(s, config.DefaultArgs("claude"), Bots{}, "/bin/zsh", "/pd", nil, nil, found)
	argv, _ := Resume(s, config.DefaultArgs("claude"), Bots{})
	argv[0] = "/bin/claude"
	if !slices.Equal(with, without) || !slices.Equal(with, Wrap("/bin/zsh", "/pd", "", argv, nil)) || asked != nil {
		t.Errorf("with an App = %q\nwithout     = %q\nasked %q", with, without, asked)
	}
}

func TestAChatRewoundResumesAtTheMessageItKeeps(t *testing.T) {
	s := state.Terminal{Provider: "claude", ConversationID: "c-1", Chat: true, ResumeAt: "5f0c2a1e-uuid", Launch: &state.Launch{Access: "auto"}}
	argv, f := Resume(s, config.DefaultArgs("claude"), Bots{})
	if f != nil {
		t.Fatal(f)
	}
	want := slices.Concat([]string{"claude", "--resume", "c-1", "--permission-mode", "auto", "--resume-session-at", "5f0c2a1e-uuid"}, chatFlags)
	if !slices.Equal(argv, want) {
		t.Fatalf("got  %q\nwant %q", argv, want)
	}
	if got := state.Parse("claude", argv); !reflect.DeepEqual(got, *s.Launch) {
		t.Fatalf("reads back as %+v", got)
	}
}

func TestAChatRewoundToBeforeItsFirstPromptStartsANewConversation(t *testing.T) {
	s := state.Terminal{Provider: "claude", ConversationID: "3f1e7a52-0c4b-4d2e-9a6f-1b2c3d4e5f60", Chat: true, Fresh: true, Launch: &state.Launch{Access: "auto"}}
	argv, f := Resume(s, config.DefaultArgs("claude"), Bots{})
	if f != nil {
		t.Fatal(f)
	}
	want := slices.Concat([]string{"claude", "--session-id", s.ConversationID, "--permission-mode", "auto"}, chatFlags)
	if !slices.Equal(argv, want) {
		t.Fatalf("got  %q\nwant %q", argv, want)
	}
}

func TestAChatVibeResumesOnTheACPServerBesideItsCommand(t *testing.T) {
	s := saved("vibe", state.Launch{Access: "ask"})
	s.Chat = true
	found := func(string) (string, bool) { return "/opt/vibe/bin/vibe", true }
	_, args, reason := resumeCmd(s, config.DefaultArgs("vibe"), Bots{}, "/bin/zsh", "/pd", nil, nil, found)
	if reason != "" || !strings.Contains(strings.Join(args, " "), "/pd pipe /opt/vibe/bin/vibe-acp --pocketd --access ask") {
		t.Fatalf("resumeCmd = %q %q", args, reason)
	}
}
