package launch

import (
	"path/filepath"
	"strconv"
	"testing"

	"pocketd/internal/accounts"
)

// Without this, the skills scan would read ~/.antigravity.
func TestAntigravityHasNoConfigDir(t *testing.T) {
	l := launcher(t, `["/p"]`)
	home := t.TempDir()
	l.d.Accounts = &accounts.Store{Root: filepath.Join(home, "accounts"), Home: home}
	if dir, err := l.ConfigDir("antigravity", "", "/p"); err != nil || dir != "" {
		t.Fatalf("%q, %v", dir, err)
	}
	if dir, _ := l.ConfigDir("claude", "", "/p"); dir != filepath.Join(home, ".claude") {
		t.Fatalf("claude's is %q", dir)
	}
}

func TestHomeStandsForASessionWithNoProjectButAnotherFolderIsRefused(t *testing.T) {
	l := launcher(t, `["/p"]`)
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("USERPROFILE", home)
	l.d.Accounts = &accounts.Store{Root: filepath.Join(home, "accounts"), Home: home}
	if dir, err := l.ConfigDir("claude", "", home); err != nil || dir != filepath.Join(home, ".claude") {
		t.Fatalf("home: %q, %v", dir, err)
	}
	if _, err := l.ConfigDir("claude", "", "/etc"); err == nil {
		t.Fatal("/etc was taken")
	}
}

func TestHomeIsAProjectOnceItIsOne(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("USERPROFILE", home)
	if launcher(t, `[`+strconv.Quote(home)+`]`).Projectless(home) {
		t.Fatal("home as a project was taken for none")
	}
	if !launcher(t, `["/p"]`).Projectless(home) {
		t.Fatal("home stood for a project")
	}
}

// A bot of no project runs in its own folder, so that folder (and no other under state/) stands for no project.
func TestABotsOwnFolderStandsForNoProject(t *testing.T) {
	l := launcher(t, `["/p"]`)
	l.Bots.State = filepath.Join(t.TempDir(), "state")
	if !l.Projectless(filepath.Join(l.Bots.State, "bots", "bot_seo")) {
		t.Fatal("a bot's own folder was refused")
	}
	for _, other := range []string{l.Bots.State, filepath.Join(l.Bots.State, "bots"), filepath.Join(l.Bots.State, "mcp"),
		filepath.Join(l.Bots.State, "bots", "bot_seo", "memory"), l.Bots.State + "/bots/..", "/etc"} {
		if l.Projectless(other) {
			t.Errorf("%s was taken for no project", other)
		}
	}
}
