package ghapp

import (
	"context"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"
)

func service(t *testing.T, appID, origin string) (*Service, *fakeGitHub, *clock) {
	c := newClock()
	f, api := serve(t, c)
	s := &Service{Dir: t.TempDir(), Helper: "!'/pd' git-credential", AppID: func() string { return appID }, LoadKey: keyFunc,
		Remote: func(string) (string, error) { return origin, nil }, API: api, Now: c.now}
	return s, f, c
}

func lookup(env []string, key string) (string, bool) {
	for _, kv := range env {
		if k, v, _ := strings.Cut(kv, "="); k == key {
			return v, true
		}
	}
	return "", false
}

func gitConfig(env []string) [][2]string {
	var out [][2]string
	for i := 0; ; i++ {
		k, ok := lookup(env, "GIT_CONFIG_KEY_"+string(rune('0'+i)))
		if !ok {
			return out
		}
		v, _ := lookup(env, "GIT_CONFIG_VALUE_"+string(rune('0'+i)))
		out = append(out, [2]string{k, v})
	}
}

func TestWithNoAppSetUpABotGetsNoGitHubCredentials(t *testing.T) {
	s, f, _ := service(t, "", "git@github.com:o/r.git")
	env := s.Env(context.Background(), "/repo", "Dev")
	if v, _ := lookup(env.Set, Mode); v != "none" {
		t.Errorf("%s = %q, env = %+v", Mode, v, env)
	}
	if why, _ := lookup(env.Set, Why); !strings.Contains(why, "no GitHub App is set up") {
		t.Errorf("%s = %q", Why, why)
	}
	if !slices.Equal(env.Unset, tokenVars) {
		t.Errorf("unset = %q, want every token var", env.Unset)
	}
	if f.mints.Load() != 0 {
		t.Error("minted a token with no App")
	}
}

func TestARepoTheAppIsNotInstalledOnGetsNoGitHubCredentials(t *testing.T) {
	for _, origin := range []string{"https://github.com/o/elsewhere.git", "https://gitlab.com/o/r.git"} {
		s, _, _ := service(t, "123", origin)
		env := s.Env(context.Background(), "/repo", "Dev")
		if v, _ := lookup(env.Set, Mode); v != "none" {
			t.Errorf("%s: %s = %q, env = %+v", origin, Mode, v, env)
		}
		if name, _ := lookup(env.Set, "GIT_AUTHOR_NAME"); name != "Dev (Zoes)" {
			t.Errorf("%s: GIT_AUTHOR_NAME = %q", origin, name)
		}
	}
}

func TestABotOnARepoTheAppIsInstalledOnActsAsTheApp(t *testing.T) {
	s, _, _ := service(t, "123", "git@github.com:o/r.git")
	env := s.Env(context.Background(), "/repo", "Dev")
	if v, _ := lookup(env.Set, Mode); v != "app" {
		t.Errorf("%s = %q", Mode, v)
	}
	want := [][2]string{
		{"credential.https://github.com.helper", ""},
		{"credential.https://github.com.helper", "!'/pd' git-credential"},
		{"credential.https://github.com.useHttpPath", "true"},
		{"url.https://github.com/.insteadOf", "git@github.com:"},
		{"url.https://github.com/.insteadOf", "ssh://git@github.com/"},
	}
	if got := gitConfig(env.Set); !slices.Equal(got, want) {
		t.Errorf("git config = %q", got)
	}
	if n, _ := lookup(env.Set, "GIT_CONFIG_COUNT"); n != "5" {
		t.Errorf("GIT_CONFIG_COUNT = %q", n)
	}
	for _, k := range []string{"GIT_AUTHOR", "GIT_COMMITTER"} {
		name, _ := lookup(env.Set, k+"_NAME")
		email, _ := lookup(env.Set, k+"_EMAIL")
		if name != "Dev (Zoes)" || email != "7+crew[bot]@users.noreply.github.com" {
			t.Errorf("%s = %s <%s>", k, name, email)
		}
	}
	if !slices.Contains(env.Unset, "GH_TOKEN") || !slices.Contains(env.Unset, "GITHUB_TOKEN") {
		t.Errorf("unset = %q", env.Unset)
	}
	dir, _ := lookup(env.Set, "GH_CONFIG_DIR")
	if dir != filepath.Join(s.Dir, "gh", "o", "r") {
		t.Errorf("GH_CONFIG_DIR = %q", dir)
	}
	hosts, err := os.ReadFile(filepath.Join(dir, "hosts.yml"))
	if err != nil || !strings.Contains(string(hosts), `oauth_token: "ghs_1"`) || !strings.Contains(string(hosts), `user: "crew[bot]"`) {
		t.Errorf("hosts.yml = %q, %v", hosts, err)
	}
	if st, err := os.Stat(filepath.Join(dir, "hosts.yml")); err != nil || st.Mode().Perm() != 0o600 {
		t.Errorf("hosts.yml mode = %v, %v", st.Mode(), err)
	}
}

func TestRefreshRewritesHostsOnlyOnceTheTokenIsDue(t *testing.T) {
	s, f, c := service(t, "123", "https://github.com/o/r")
	env := s.Env(context.Background(), "/repo", "Dev")
	dir, _ := lookup(env.Set, "GH_CONFIG_DIR")
	c.pass(30 * time.Minute)
	s.Refresh(context.Background())
	if f.mints.Load() != 1 {
		t.Errorf("mints at 30 minutes = %d, want 1", f.mints.Load())
	}
	c.pass(26 * time.Minute)
	s.Refresh(context.Background())
	hosts, _ := os.ReadFile(filepath.Join(dir, "hosts.yml"))
	if f.mints.Load() != 2 || !strings.Contains(string(hosts), `"ghs_2"`) {
		t.Errorf("at 56 minutes: mints = %d, hosts.yml = %q", f.mints.Load(), hosts)
	}
}

func TestTokenIsTheInstallationTokenOfTheRepo(t *testing.T) {
	s, f, _ := service(t, "123", "")
	if tok, err := s.Token(context.Background(), "o/r"); err != nil || tok != "ghs_1" {
		t.Errorf("Token = %q, %v", tok, err)
	}
	if got := f.mintBodies(); !slices.Equal(got, []string{`{"repositories":["r"]}`}) {
		t.Errorf("mint bodies = %q, want the token narrowed to r", got)
	}
	if _, err := s.Token(context.Background(), "o/elsewhere"); err == nil {
		t.Error("a token for a repo the App isn't on")
	}
}

func TestRepoReadsGitHubRemotesOnly(t *testing.T) {
	for url, want := range map[string]string{
		"https://github.com/o/r.git":                   "o/r",
		"https://github.com/o/r":                       "o/r",
		"https://x-access-token@github.com/o/r.js.git": "o/r.js",
		"git@github.com:o/r.git":                       "o/r",
		"ssh://git@github.com/o/r.git":                 "o/r",
		"ssh://git@github.com:22/o/r.git":              "o/r",
		"github.com/o/r":                               "o/r",
		"github.com:o/r.git":                           "o/r",
		"git@GitHub.com:O/R.git":                       "o/r",
		"HTTPS://GITHUB.COM/O/R":                       "o/r",
		"https://gitlab.com/o/r.git":                   "",
		"https://github.com/o":                         "",
		"git@github-work:o/r.git":                      "",
		"https://github.com.evil.com/o/r":              "",
		"https://evil.com/github.com/o/r":              "",
	} {
		if got, _ := Repo(url); got != want {
			t.Errorf("Repo(%q) = %q, want %q", url, got, want)
		}
	}
}

// Two bots in one repo share the repo's narrowed token but each has its own folder, and commits under its name.
func TestEachBotInARepoHasItsOwnFolderAndCommitsUnderItsName(t *testing.T) {
	s, f, _ := service(t, "123", "git@github.com:o/r.git")
	ctx := context.Background()
	pm := s.Env(ctx, "/repo", "PM")
	qa := s.Env(ctx, "/repo", "QA")
	pmDir, _ := lookup(pm.Set, "ZDOTDIR")
	qaDir, _ := lookup(qa.Set, "ZDOTDIR")
	if pmDir == qaDir || filepath.Dir(pmDir) != filepath.Join(s.Dir, "app", "o", "r") || filepath.Dir(qaDir) != filepath.Join(s.Dir, "app", "o", "r") {
		t.Fatalf("ZDOTDIR: PM %q, QA %q; want two folders under app/o/r", pmDir, qaDir)
	}
	for dir, name := range map[string]string{pmDir: "PM (Zoes)", qaDir: "QA (Zoes)"} {
		zsh, err := os.ReadFile(filepath.Join(dir, "identity.zsh"))
		if err != nil || !strings.Contains(string(zsh), "export GIT_AUTHOR_NAME='"+name+"'") {
			t.Errorf("%s/identity.zsh = %q, %v; want the author %q", dir, zsh, err, name)
		}
	}
	pmGh, _ := lookup(pm.Set, "GH_CONFIG_DIR")
	qaGh, _ := lookup(qa.Set, "GH_CONFIG_DIR")
	if pmGh != qaGh {
		t.Errorf("GH_CONFIG_DIR: PM %q, QA %q; want the repo's one folder", pmGh, qaGh)
	}
	if got := f.mintBodies(); !slices.Equal(got, []string{`{"repositories":["r"]}`}) {
		t.Errorf("mint bodies = %q, want one token narrowed to r", got)
	}
}

// With no App, each bot still gets a folder of its own, so one bot's author never lands in another's shells.
func TestEachBotWithNoAppHasItsOwnFolder(t *testing.T) {
	s, _, _ := service(t, "", "git@github.com:o/r.git")
	pm := s.Env(context.Background(), "/repo", "PM")
	qa := s.Env(context.Background(), "/repo", "QA")
	pmDir, _ := lookup(pm.Set, "ZDOTDIR")
	qaDir, _ := lookup(qa.Set, "ZDOTDIR")
	if pmDir == qaDir || filepath.Dir(pmDir) != filepath.Join(s.Dir, "none") {
		t.Fatalf("ZDOTDIR: PM %q, QA %q; want two folders under none", pmDir, qaDir)
	}
	zsh, err := os.ReadFile(filepath.Join(pmDir, "identity.zsh"))
	if err != nil || !strings.Contains(string(zsh), "export GIT_AUTHOR_NAME='PM (Zoes)'") {
		t.Errorf("PM's identity.zsh = %q, %v", zsh, err)
	}
}

// No bot name, however odd, makes a folder outside Dir.
func TestABotsFolderStaysInsideDirWhateverItsName(t *testing.T) {
	for _, name := range []string{"../../x", "PM", "pm!", "", "QA / Design"} {
		got := slug(name)
		if got == "" || strings.ContainsAny(got, `/\.`) {
			t.Errorf("slug(%q) = %q", name, got)
		}
	}
	if slug("PM") == slug("pm!") {
		t.Error("two names share a folder")
	}
}

// A repo whose owner or name is . or .. is no repo pocketd names a folder after.
func TestARepoNamedDotOrDotDotIsNotAGitHubRepo(t *testing.T) {
	for _, url := range []string{"https://github.com/o/..", "https://github.com/../r", "git@github.com:o/.", "https://github.com/./r.git"} {
		if repo, ok := Repo(url); ok {
			t.Errorf("Repo(%q) = %q", url, repo)
		}
	}
}

// Refresh keeps a 0.1.81 installation folder on the wide token and each repo folder on its narrowed one.
func TestRefreshKeepsLegacyAndRepoFoldersCurrent(t *testing.T) {
	s, f, c := service(t, "123", "https://github.com/o/r")
	ctx := context.Background()
	if err := WriteConfig(filepath.Join(s.Dir, "42"), "ghs_old", "crew[bot]"); err != nil {
		t.Fatal(err)
	}
	env := s.Env(ctx, "/repo", "Dev")
	repoDir, _ := lookup(env.Set, "GH_CONFIG_DIR")
	c.pass(56 * time.Minute)
	s.Refresh(ctx)
	legacy, _ := os.ReadFile(filepath.Join(s.Dir, "42", "hosts.yml"))
	repo, _ := os.ReadFile(filepath.Join(repoDir, "hosts.yml"))
	if strings.Contains(string(legacy), "ghs_old") || strings.Contains(string(repo), `"ghs_1"`) {
		t.Errorf("after 56 minutes: legacy hosts.yml = %q, repo hosts.yml = %q", legacy, repo)
	}
	bodies := f.mintBodies()
	narrowed := 0
	for _, b := range bodies {
		if b == `{"repositories":["r"]}` {
			narrowed++
		}
	}
	if !slices.Contains(bodies, ``) || narrowed < 2 {
		t.Errorf("mint bodies = %q; want the legacy folder's wide mint and a second narrowed mint", bodies)
	}
}
