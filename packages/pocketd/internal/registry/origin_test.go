package registry

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// git runs in a home with no config of the user's, whose url.insteadOf would rewrite the origins the tests read back.
func git(t *testing.T, dir string, args ...string) {
	t.Helper()
	t.Setenv("GIT_CONFIG_GLOBAL", os.DevNull)
	t.Setenv("GIT_CONFIG_NOSYSTEM", "1")
	cmd := exec.Command("git", append([]string{"-C", dir, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"}, args...)...)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
}

func repoWithOrigin(t *testing.T, url string) string {
	t.Helper()
	dir := t.TempDir()
	git(t, dir, "init", "-q", "-b", "main")
	if url != "" {
		git(t, dir, "remote", "add", "origin", url)
	}
	return dir
}

func originOf(t *testing.T, r *Registry, path string) string {
	t.Helper()
	for _, p := range r.List().Projects {
		if p.Path == path {
			return p.Origin
		}
	}
	t.Fatalf("%s is not listed", path)
	return ""
}

func TestRegistryListGivesEachProjectItsGitOrigin(t *testing.T) {
	withRemote, bare, plain := repoWithOrigin(t, "git@github.com:me/app.git"), repoWithOrigin(t, ""), t.TempDir()
	r := open(t, newDB(t))
	for _, p := range []string{withRemote, bare, plain} {
		if err := r.AddProject(p, nil); err != nil {
			t.Fatal(err)
		}
	}
	if got := originOf(t, r, withRemote); got != "git@github.com:me/app.git" {
		t.Errorf("origin %q", got)
	}
	if got := originOf(t, r, bare); got != "" {
		t.Errorf("a repo with no origin got %q", got)
	}
	if got := originOf(t, r, plain); got != "" {
		t.Errorf("a folder that isn't a repo got %q", got)
	}
}

func TestAProjectInAWorktreeHasItsMainRepoOrigin(t *testing.T) {
	main := repoWithOrigin(t, "https://github.com/me/app.git")
	git(t, main, "commit", "-q", "--allow-empty", "-m", "x")
	tree := filepath.Join(t.TempDir(), "tree")
	git(t, main, "worktree", "add", "-q", "-b", "side", tree)
	r := open(t, newDB(t))
	if err := r.AddProject(tree, nil); err != nil {
		t.Fatal(err)
	}
	if got := originOf(t, r, tree); got != "https://github.com/me/app.git" {
		t.Errorf("origin %q", got)
	}
}

func TestTheOriginIsReadAgainOnlyWhenTheGitConfigChanges(t *testing.T) {
	dir := repoWithOrigin(t, "https://github.com/me/app.git")
	r := open(t, newDB(t))
	if err := r.AddProject(dir, nil); err != nil {
		t.Fatal(err)
	}
	config := filepath.Join(dir, ".git", "config")
	fi, err := os.Stat(config)
	if err != nil {
		t.Fatal(err)
	}
	if got := originOf(t, r, dir); got != "https://github.com/me/app.git" {
		t.Fatalf("origin %q", got)
	}

	git(t, dir, "remote", "set-url", "origin", "https://github.com/me/api.git")
	if err := os.Chtimes(config, fi.ModTime(), fi.ModTime()); err != nil {
		t.Fatal(err)
	}
	if got := originOf(t, r, dir); got != "https://github.com/me/app.git" {
		t.Errorf("an unchanged config was read again: %q", got)
	}

	later := fi.ModTime().Add(time.Minute)
	if err := os.Chtimes(config, later, later); err != nil {
		t.Fatal(err)
	}
	if got := originOf(t, r, dir); got != "https://github.com/me/api.git" {
		t.Errorf("a changed config was not read again: %q", got)
	}
}

func TestAFolderTurnedIntoARepoGetsItsOrigin(t *testing.T) {
	dir := t.TempDir()
	r := open(t, newDB(t))
	if err := r.AddProject(dir, nil); err != nil {
		t.Fatal(err)
	}
	if got := originOf(t, r, dir); got != "" {
		t.Fatalf("origin %q", got)
	}
	git(t, dir, "init", "-q", "-b", "main")
	git(t, dir, "remote", "add", "origin", "https://github.com/me/app.git")
	if got := originOf(t, r, dir); got != "https://github.com/me/app.git" {
		t.Errorf("origin %q", got)
	}
}

func TestOriginStaysOutOfTheJSONWhenThereIsNone(t *testing.T) {
	r := open(t, newDB(t))
	if err := r.AddProject(t.TempDir(), nil); err != nil {
		t.Fatal(err)
	}
	if raw := marshal(r.List()); strings.Contains(raw, `"origin"`) {
		t.Errorf("registry.list carries an empty origin: %s", raw)
	}
}
