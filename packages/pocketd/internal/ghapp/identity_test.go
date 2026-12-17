package ghapp

import (
	"context"
	"crypto/rsa"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"
)

func TestEveryFailureWhileABotStartsLeavesItWithNoGitHubCredentials(t *testing.T) {
	check := func(t *testing.T, s *Service) {
		t.Helper()
		env := s.Env(context.Background(), "/repo", "Dev")
		if v, _ := lookup(env.Set, Mode); v != "none" {
			t.Errorf("%s = %q: the bot starts on the user's own gh and git login", Mode, v)
		}
		if why, _ := lookup(env.Set, Why); why == "" {
			t.Error("the PM is never told why the bot has no GitHub credentials")
		}
		if !slices.Equal(env.Unset, tokenVars) {
			t.Errorf("unset = %q, want every token var", env.Unset)
		}
		dir, _ := lookup(env.Set, "GH_CONFIG_DIR")
		if !strings.HasPrefix(dir, s.Dir) {
			t.Errorf("GH_CONFIG_DIR = %q, want a folder of pocketd's with no gh login in it", dir)
		}
		if global, _ := lookup(env.Set, "GIT_CONFIG_GLOBAL"); !strings.HasPrefix(global, s.Dir) {
			t.Errorf("GIT_CONFIG_GLOBAL = %q, want the bot's own, not the user's", global)
		}
	}
	t.Run("GitHub answers 503 while the bot starts", func(t *testing.T) {
		srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			http.Error(w, "unavailable", http.StatusServiceUnavailable)
		}))
		t.Cleanup(srv.Close)
		check(t, &Service{Dir: t.TempDir(), Helper: "!'/pd' git-credential", AppID: func() string { return "123" },
			LoadKey: keyFunc, Remote: func(string) (string, error) { return "git@github.com:o/r.git", nil }, API: srv.URL})
	})
	t.Run("the Keychain doesn't hand the key over", func(t *testing.T) {
		s, _, _ := service(t, "123", "git@github.com:o/r.git")
		s.LoadKey = func() (*rsa.PrivateKey, error) { return nil, errors.New("the GitHub App's key isn't in the Keychain") }
		check(t, s)
	})
	t.Run("origin names GitHub through an ssh host alias", func(t *testing.T) {
		s, _, _ := service(t, "123", "git@github-work:o/r.git")
		check(t, s)
	})
	t.Run("the folder has no origin to read", func(t *testing.T) {
		s, _, _ := service(t, "123", "")
		s.Remote = func(string) (string, error) { return "", errors.New("not a git repository") }
		check(t, s)
	})
}

func TestAnAppRepoUnderAnotherRemoteSpellingActsAsTheApp(t *testing.T) {
	for _, origin := range []string{"ssh://git@github.com:22/o/r.git", "github.com/o/r", "https://GitHub.com/O/R.git", "git@github.com:o/r"} {
		s, _, _ := service(t, "123", origin)
		env := s.Env(context.Background(), "/repo", "Dev")
		if v, _ := lookup(env.Set, Mode); v != "app" {
			t.Errorf("origin %s (the App is installed on o/r): %s = %q", origin, Mode, v)
		}
	}
}

// git itself says where a push goes and which helper signs it, with the env a Bot gets and a user whose own
// git config sends GitHub over ssh.
func TestABotsGitIgnoresTheUsersConfigAndCannotUseTheirSSHKey(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("no git")
	}
	const userConfig = "[url \"git@github.com:\"]\n\tinsteadOf = https://github.com/\n\tpushInsteadOf = https://github.com/\n" +
		"[credential]\n\thelper = the-users-own\n"
	// inRepo runs git in a fresh repository of a user whose own git config sends GitHub over ssh, with the
	// env the Bot's shell exports.
	inRepo := func(t *testing.T, env Env) func(args ...string) (string, error) {
		t.Helper()
		home, repo := t.TempDir(), t.TempDir()
		if err := os.WriteFile(filepath.Join(home, ".gitconfig"), []byte(userConfig), 0o600); err != nil {
			t.Fatal(err)
		}
		run := func(args ...string) (string, error) {
			cmd := exec.Command("git", args...)
			cmd.Dir = repo
			cmd.Env = append([]string{"HOME=" + home, "PATH=" + os.Getenv("PATH"), "GIT_TERMINAL_PROMPT=0"}, env.Set...)
			out, err := cmd.CombinedOutput()
			return strings.TrimSpace(string(out)), err
		}
		if out, err := run("init", "-q"); err != nil {
			t.Fatalf("git init: %v: %s", err, out)
		}
		return run
	}
	app, _, _ := service(t, "123", "https://github.com/o/r.git")
	appEnv := app.Env(context.Background(), "/repo", "Dev")
	if v, _ := lookup(appEnv.Set, Mode); v != "app" {
		t.Fatalf("%s = %q", Mode, v)
	}
	for _, origin := range []string{"https://github.com/o/r.git", "git@github.com:o/r.git"} {
		git := inRepo(t, appEnv)
		if out, err := git("remote", "add", "origin", origin); err != nil {
			t.Fatalf("git remote add: %v: %s", err, out)
		}
		out, err := git("remote", "get-url", "--push", "origin")
		if err != nil || !strings.HasPrefix(out, "https://github.com/") {
			t.Errorf("in app mode git pushes %s to %q (%v): ssh would sign in with the user's own key, and the App's credential helper is never asked", origin, out, err)
		}
	}
	git := inRepo(t, appEnv)
	out, err := git("config", "--get-all", "credential.https://github.com.helper")
	if err != nil || !strings.Contains(out, "git-credential") || strings.Contains(out, "the-users-own") {
		t.Errorf("the helper for github.com is %q (%v), want the App's and nothing of the user's", out, err)
	}
	if out, err := git("config", "--get-all", "credential.helper"); err == nil {
		t.Errorf("the user's own credential helper still applies: %q", out)
	}
	none, _, _ := service(t, "", "")
	noneGit := inRepo(t, none.Env(context.Background(), "/repo", "Dev"))
	out, err = noneGit("ls-remote", "git@github-work:o/r.git")
	if err == nil {
		t.Errorf("with no App set up a bot's git reached an ssh remote: %q", out)
	}
	if !strings.Contains(out, "pocketd:") {
		t.Errorf("git said %q, want pocketd's own reason for refusing ssh", out)
	}
}

// pocketd hands its terminals down to the pocketd that replaces it (cmd/pocketd/serve.go, handoff), so a Bot
// runs on across an upgrade. The new pocketd starts a new Service over the same state folder.
func TestARunningBotsGhLoginIsRefreshedBeforeItExpiresAcrossAPocketdUpgrade(t *testing.T) {
	s, f, c := service(t, "123", "https://github.com/o/r")
	ctx := context.Background()
	env := s.Env(ctx, "/repo", "Dev")
	dir, _ := lookup(env.Set, "GH_CONFIG_DIR")
	next := &Service{Dir: s.Dir, Helper: s.Helper, AppID: s.AppID, LoadKey: s.LoadKey, Remote: s.Remote, API: s.API, Now: s.Now}
	for range 61 {
		c.pass(time.Minute)
		next.Refresh(ctx) // Run's tick while a Bot session runs
	}
	hosts, err := os.ReadFile(filepath.Join(dir, "hosts.yml"))
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(hosts), `"ghs_1"`) {
		t.Errorf("61 minutes after the bot started, the hosts.yml its gh reads still holds the token minted before the upgrade, which expired a minute ago (tokens minted: %d):\n%s", f.mints.Load(), hosts)
	}
}

// claude runs every Bash tool call as a fresh `zsh -c`, and zsh reads .zshenv for every shell, so a token the
// user exports there is back in each of a Bot's commands unless the Bot's own ZDOTDIR takes over.
func TestABotsEveryShellDropsTheUsersGitHubTokenAndKeepsTheirSetup(t *testing.T) {
	zsh, err := exec.LookPath("zsh")
	if err != nil {
		t.Skip("no zsh")
	}
	home := t.TempDir()
	if err := os.WriteFile(filepath.Join(home, ".zshenv"), []byte("export GH_TOKEN=user-token\nexport USERS_OWN_SETUP=1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	s, _, _ := service(t, "123", "https://github.com/o/r.git")
	env := s.Env(context.Background(), "/repo", "Dev")
	want, _ := lookup(env.Set, "GH_CONFIG_DIR")
	// What a Bot's claude is started with: the user's env, their tokens unset, then the Bot's own env.
	shell := append([]string{"HOME=" + home, "PATH=" + os.Getenv("PATH")}, env.Set...)
	cmd := exec.Command(zsh, "-c", `print -r -- "token=${GH_TOKEN:-none} setup=${USERS_OWN_SETUP:-no} config=${GH_CONFIG_DIR:-none}"`)
	cmd.Env = shell
	out, err := cmd.CombinedOutput()
	got := strings.TrimSpace(string(out))
	if err != nil {
		t.Fatalf("zsh -c: %v: %s", err, got)
	}
	if !strings.Contains(got, "token=none") {
		t.Errorf("a bot's Bash tool call runs with %q: the user's GH_TOKEN from ~/.zshenv is back beside the App's GH_CONFIG_DIR", got)
	}
	if !strings.Contains(got, "setup=1") {
		t.Errorf("a bot's Bash tool call runs with %q: the user's own .zshenv no longer runs, so the bot lost their PATH and tools", got)
	}
	if !strings.Contains(got, "config="+want) {
		t.Errorf("a bot's Bash tool call runs with %q, want the App's gh config folder %q", got, want)
	}
}

// An own-login bot keeps the owner's gh login as the launch env has it, and its skills learn it is "owner".
func TestAnOwnLoginBotKeepsTheOwnersGhLoginAndSaysSo(t *testing.T) {
	env := OwnerEnv("/repo")
	if v, ok := lookup(env.Set, IdentityVar); !ok || v != "owner" {
		t.Errorf("%s = %q, %v; want owner", IdentityVar, v, ok)
	}
	if !slices.Contains(env.Unset, Mode) || !slices.Contains(env.Unset, Why) {
		t.Errorf("unset = %q; want the App mode's %s and %s gone", env.Unset, Mode, Why)
	}
	for _, kv := range env.Set {
		k, _, _ := strings.Cut(kv, "=")
		if k != IdentityVar {
			t.Errorf("sets %s; own-login mode must leave the owner's own git, gh and shell config alone", kv)
		}
	}
	for _, v := range tokenVars {
		if slices.Contains(env.Unset, v) {
			t.Errorf("unsets %s, the owner's own login", v)
		}
	}
}

// Every App-mode env says "app", whether the App acts or there are no credentials at all.
func TestAnAppModeBotSaysItsIdentityIsTheApp(t *testing.T) {
	withApp, _, _ := service(t, "123", "git@github.com:o/r.git")
	noApp, _, _ := service(t, "", "git@github.com:o/r.git")
	for name, env := range map[string]Env{
		"the App":       withApp.Env(context.Background(), "/repo", "Dev"),
		"no App":        noApp.Env(context.Background(), "/repo", "Dev"),
		"no own folder": NoCreds("Dev", "no state folder"),
	} {
		if v, _ := lookup(env.Set, IdentityVar); v != "app" {
			t.Errorf("%s: %s = %q, want app", name, IdentityVar, v)
		}
	}
}
