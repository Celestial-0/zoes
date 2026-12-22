package worktree

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"
	"time"

	"pocketd/internal/registry"
)

func registered(p string, r registry.Repo) registry.File {
	return registry.File{Projects: []string{p}, Repos: map[string]registry.Repo{p: r}}
}

// worktreesIn registers p with its new worktrees going straight into dir.
func worktreesIn(p, dir string) registry.File {
	f := registered(p, registry.Repo{Name: filepath.Base(dir)})
	f.Worktree.Root = filepath.Dir(dir)
	return f
}

func TestANameMustBeFreeAndValidForGit(t *testing.T) {
	taken := []string{"main", "Foo", "fix/login"}
	if err := Validate("fix-login_2.0", taken); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"main", "foo", "fix"} {
		if err := Validate(name, taken); Code(err) != "worktree_exists" {
			t.Errorf("%q: %v", name, err)
		}
	}
	for _, name := range []string{"", "fix login", "fix/login", "-x", ".x", "x.", "a..b", "x.lock", "tên", "HEAD"} {
		if err := Validate(name, taken); Code(err) != "invalid_name" {
			t.Errorf("%q: %v", name, err)
		}
	}
}

func TestTakenNamesAreBranchesRemoteBranchesAndFolders(t *testing.T) {
	p := repo(t)
	git(t, p, "branch", "feat/x")
	git(t, p, "update-ref", "refs/remotes/origin/calm-lynx", "HEAD")
	dir := t.TempDir()
	os.Mkdir(filepath.Join(dir, "old"), 0o755)
	taken, err := Taken(p, dir)
	if err != nil || !slices.Contains(taken, "main") || !slices.Contains(taken, "feat/x") || !slices.Contains(taken, "calm-lynx") || !slices.Contains(taken, "old") {
		t.Fatalf("taken = %v, %v", taken, err)
	}
}

func TestTheProjectsOwnBranchNamesAreReservedInAnyCase(t *testing.T) {
	p := repo(t)
	git(t, p, "branch", "-m", "main", "work")
	git(t, p, "update-ref", "refs/remotes/origin/release-7", "HEAD")
	for _, name := range []string{"main", "Master", "TRUNK", "develop", "dev", "work", "release-7"} {
		if !Reserved(p, name) {
			t.Errorf("%q isn't reserved", name)
		}
	}
	for _, name := range []string{"calm-otter", "pr/7", "maintain"} {
		if Reserved(p, name) {
			t.Errorf("%q is reserved", name)
		}
	}
}

func TestTheDefaultBaseIsMainThenMasterThenTheCurrentBranchThenHEADNeverTheNewestBranch(t *testing.T) {
	p := repo(t)
	git(t, p, "branch", "-m", "main", "master")
	if got := defaultBase(p); got != "master" {
		t.Fatalf("master: %s", got)
	}
	git(t, p, "branch", "-m", "master", "work")
	if got := defaultBase(p); got != "work" {
		t.Fatalf("the current branch: %s", got)
	}
	git(t, p, "branch", "later")
	git(t, p, "checkout", "-q", "--detach")
	git(t, p, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "ahead", "--date", "2099-01-01T00:00:00", "--allow-empty")
	git(t, p, "branch", "forged", "HEAD")
	if got := defaultBase(p); got != "HEAD" {
		t.Fatalf("detached, with only branches that aren't the usual: %s", got)
	}
}

func TestWorktreesGoUnderTheRootElseUnderTheReleaseHome(t *testing.T) {
	home := t.TempDir()
	setHome(t, home)
	if runtime.GOOS != "windows" {
		os.Mkdir(filepath.Join(home, ".zoes"), 0o700)
		os.Symlink(filepath.Join(home, ".zoes"), filepath.Join(home, ".anywhere"))
	}
	for _, c := range []struct {
		repo registry.Repo
		want string
	}{
		{registry.Repo{Name: "Pocket"}, filepath.Join(home, ".zoes", "worktrees", "Pocket")},
		{registry.Repo{}, filepath.Join(home, ".zoes", "worktrees", "pocket")},
	} {
		if got := Dir(registered("/w/pocket", c.repo), "/w/pocket"); got != c.want {
			t.Errorf("%+v: got %s", c.repo, got)
		}
	}
	rooted := registered("/w/pocket", registry.Repo{Name: "Pocket"})
	rooted.Worktree.Root = "/wt"
	if got := Dir(rooted, "/w/pocket"); got != filepath.Join("/wt", "Pocket") {
		t.Errorf("under the root: got %s", got)
	}
}

func TestTheDeepestRegisteredFolderContainsADir(t *testing.T) {
	f := registry.File{Projects: []string{"/w", "/w/pocket"}, Worktree: registry.Worktree{Root: "/wt"}}
	setHome(t, "/home/me")
	for dir, want := range map[string]string{"/w/pocket/src": "/w/pocket", "/w/other": "/w", "/wt/pocket/calm-otter": "/w/pocket", "/home/me/.worktrees/pocket/calm-otter": "/w/pocket"} {
		if got, ok := Containing(f, dir); !ok || got != want {
			t.Errorf("%s: got %q", dir, got)
		}
	}
	if _, ok := Containing(f, "/elsewhere"); ok {
		t.Error("/elsewhere is in a project")
	}
}

func TestCreateBranchesFromMainIntoItsWorktreesFolder(t *testing.T) {
	p := repo(t)
	git(t, p, "switch", "-q", "-c", "dev")
	git(t, p, "commit", "-q", "--allow-empty", "-m", "dev")
	root, _ := filepath.EvalSymlinks(t.TempDir())
	wt := filepath.Join(root, "wt")
	c, err := Create(worktreesIn(p, wt), p, "fix-login", "")
	if err != nil || c.Path != filepath.Join(wt, "fix-login") || c.Branch != "fix-login" || c.Base != "main" {
		t.Fatalf("%+v, %v", c, err)
	}
	if head, main := git(t, c.Path, "rev-parse", "HEAD"), git(t, p, "rev-parse", "main"); head != main {
		t.Fatalf("HEAD %s, main %s", head, main)
	}
}

func TestCreateTakesAnExplicitBaseAndDefaultsUnderTheReleaseHomeNotYetMoved(t *testing.T) {
	home, _ := filepath.EvalSymlinks(t.TempDir())
	setHome(t, home)
	os.Mkdir(filepath.Join(home, ".anywhere"), 0o700)
	p := repo(t)
	c, err := Create(registered(p, registry.Repo{}), p, "calm-otter", "main")
	if want := filepath.Join(home, ".anywhere", "worktrees", "pocket", "calm-otter"); err != nil || c.Path != want || c.Base != "main" {
		t.Fatalf("%+v, %v", c, err)
	}
}

func TestAWorktreesFolderBehindASymlinkGivesThePathListReports(t *testing.T) {
	p := repo(t)
	link := filepath.Join(t.TempDir(), "wt")
	if err := os.Symlink(t.TempDir(), link); err != nil {
		symlinkFailed(t, err)
	}
	c, err := Create(worktreesIn(p, link), p, "calm-otter", "")
	ws, _ := List(p)
	if err != nil || len(ws) != 2 || c.Path != ws[1].Path {
		t.Fatalf("created %q, listed %+v, %v", c.Path, ws, err)
	}
}

func TestARootBehindASymlinkContainsTheRealPathsGitReports(t *testing.T) {
	p := repo(t)
	real, _ := filepath.EvalSymlinks(t.TempDir())
	link := filepath.Join(t.TempDir(), "root")
	if err := os.Symlink(real, link); err != nil {
		symlinkFailed(t, err)
	}
	f := registered(p, registry.Repo{Name: "Pocket"})
	f.Worktree.Root = link
	c, err := Create(f, p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	for _, dir := range []string{c.Path, filepath.Join(link, "Pocket", "calm-otter")} {
		if got, ok := Containing(f, dir); !ok || got != p {
			t.Errorf("%s: got %q, %v", dir, got, ok)
		}
	}
}

func TestARepoWithoutBranchesBranchesFromHEAD(t *testing.T) {
	p := repo(t)
	git(t, p, "checkout", "-q", "--detach")
	git(t, p, "branch", "-q", "-D", "main")
	c, err := Create(worktreesIn(p, filepath.Join(t.TempDir(), "wt")), p, "calm-otter", "")
	if err != nil || c.Base != "HEAD" {
		t.Fatalf("%+v, %v", c, err)
	}
	if head, at := git(t, c.Path, "rev-parse", "HEAD"), git(t, p, "rev-parse", "HEAD"); head != at {
		t.Fatalf("HEAD %s, repo at %s", head, at)
	}
}

func TestCreateRefusesATakenNameBeforeGitRuns(t *testing.T) {
	p := repo(t)
	wt := filepath.Join(t.TempDir(), "wt")
	if _, err := Create(worktreesIn(p, wt), p, "MAIN", ""); Code(err) != "worktree_exists" {
		t.Fatal(err)
	}
	if _, err := os.Stat(wt); !os.IsNotExist(err) {
		t.Fatalf("folder made: %v", err)
	}
}

func TestCreateInAFolderThatIsNotARepoFailsWithGitsError(t *testing.T) {
	p := t.TempDir()
	if _, err := Create(registered(p, registry.Repo{}), p, "x", ""); err == nil || !strings.Contains(err.Error(), "not a git repository") {
		t.Fatal(err)
	}
}

func TestCreateRefusesAProjectThatIsNotRegistered(t *testing.T) {
	p := repo(t)
	if _, err := Create(registry.File{}, p, "x", ""); Code(err) != "unknown_project" {
		t.Fatal(err)
	}
}

func TestRemoveKeepsTheBranchAndRefusesTheMainWorktree(t *testing.T) {
	p := repo(t)
	f := worktreesIn(p, filepath.Join(t.TempDir(), "wt"))
	c, err := Create(f, p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	os.WriteFile(filepath.Join(c.Path, "dirty.txt"), []byte("x"), 0o644)
	if err := Remove(f, p, c.Path); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(c.Path); !os.IsNotExist(err) {
		t.Fatalf("folder kept: %v", err)
	}
	if b := git(t, p, "branch", "--list", "calm-otter"); b != "calm-otter" {
		t.Fatalf("branch = %q", b)
	}
	if err := Remove(f, p, p); Code(err) != "main_worktree" {
		t.Fatal(err)
	}
	if err := Remove(f, p, "/nowhere"); Code(err) != "unknown_worktree" {
		t.Fatal(err)
	}
}

// held makes a folder in the Worktree at tree that nothing can be deleted from, as one a dev server keeps writing in.
func held(t *testing.T, tree string) (release func()) {
	t.Helper()
	if runtime.GOOS == "windows" || os.Getuid() == 0 {
		t.Skip("a read-only folder doesn't stop its files' deletion here")
	}
	dir := filepath.Join(tree, "cache")
	os.Mkdir(dir, 0o755)
	os.WriteFile(filepath.Join(dir, "deps.json"), nil, 0o644)
	os.Chmod(dir, 0o555)
	release = func() { os.Chmod(dir, 0o755) }
	t.Cleanup(release)
	return release
}

func TestRemoveFinishesAFolderGitForgotWithoutDeleting(t *testing.T) {
	p := repo(t)
	f := worktreesIn(p, filepath.Join(t.TempDir(), "wt"))
	c, err := Create(f, p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	release := held(t, c.Path)
	os.Symlink(p, filepath.Join(c.Path, "cache-link"))
	go func() {
		for {
			if _, err := os.Stat(filepath.Join(p, ".git", "worktrees", "calm-otter")); err != nil {
				release()
				return
			}
			time.Sleep(time.Millisecond)
		}
	}()
	if err := Remove(f, p, c.Path); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(c.Path); !os.IsNotExist(err) {
		t.Fatalf("folder kept: %v", err)
	}
	if status := git(t, p, "status", "--porcelain"); status != "" {
		t.Fatalf("the folder a link led to lost files:\n%s", status)
	}
}

func TestRemoveSaysWhichFolderItCouldNotDelete(t *testing.T) {
	p := repo(t)
	f := worktreesIn(p, filepath.Join(t.TempDir(), "wt"))
	c, err := Create(f, p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	held(t, c.Path)
	err = Remove(f, p, c.Path)
	if !errors.Is(err, ErrFolderStays) || !strings.Contains(err.Error(), c.Path) {
		t.Fatal(err)
	}
}

func TestAFolderSwappedForALinkIsNotFollowed(t *testing.T) {
	dir := t.TempDir()
	path, other := filepath.Join(dir, "calm-otter"), filepath.Join(dir, "other")
	os.Mkdir(path, 0o755)
	os.Mkdir(other, 0o755)
	os.WriteFile(filepath.Join(other, "work.txt"), nil, 0o644)
	was, err := os.Lstat(path)
	if err != nil {
		t.Fatal(err)
	}
	os.Remove(path)
	if err := os.Symlink(other, path); err != nil {
		t.Skip(err)
	}
	if err := removeFolder(path, was); !errors.Is(err, ErrFolderStays) {
		t.Errorf("got %v", err)
	}
	if _, err := os.Stat(filepath.Join(other, "work.txt")); err != nil {
		t.Fatalf("the link's target lost its file: %v", err)
	}
}

func TestRemoveLeavesAWorktreeGitKeeps(t *testing.T) {
	p := repo(t)
	f := worktreesIn(p, filepath.Join(t.TempDir(), "wt"))
	c, err := Create(f, p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	git(t, p, "worktree", "lock", c.Path)
	if err := Remove(f, p, c.Path); err == nil || !strings.Contains(err.Error(), "locked") {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(c.Path, ".git")); err != nil {
		t.Fatalf("a locked worktree was deleted: %v", err)
	}
}

func TestABaseThatLooksLikeAFlagIsNotAnOption(t *testing.T) {
	p := repo(t)
	wt := filepath.Join(t.TempDir(), "wt")
	if _, err := Add(worktreesIn(p, wt), p, "calm-otter", "--lock"); err == nil {
		t.Fatal("git took the base as an option")
	}
	if _, err := os.Stat(filepath.Join(wt, "calm-otter")); !os.IsNotExist(err) {
		t.Fatalf("worktree made: %v", err)
	}
}

// pushed is a repo whose main is on a bare origin; advance makes a commit on
// origin's main that the repo hasn't fetched.
func pushed(t *testing.T) (p string, advance func() string) {
	p = repo(t)
	origin := filepath.Join(filepath.Dir(p), "origin.git")
	git(t, p, "clone", "-q", "--bare", p, origin)
	git(t, p, "remote", "add", "origin", origin)
	git(t, p, "fetch", "-q", "origin")
	return p, func() string {
		c := git(t, origin, "commit-tree", "-p", "main", "-m", "remote", git(t, origin, "rev-parse", "main^{tree}"))
		git(t, origin, "update-ref", "refs/heads/main", c)
		return c
	}
}

func planned(t *testing.T, p string) Plan {
	t.Helper()
	plan, err := Prepare(worktreesIn(p, filepath.Join(t.TempDir(), "wt")), p, "calm-otter", "")
	if err != nil {
		t.Fatal(err)
	}
	return plan
}

func startsAt(t *testing.T, plan Plan) string {
	t.Helper()
	c, err := plan.Add()
	if err != nil {
		t.Fatal(err)
	}
	if up := exec.Command("git", "-C", c.Path, "rev-parse", "@{upstream}").Run(); up == nil {
		t.Fatal("the new branch tracks a remote")
	}
	return git(t, c.Path, "rev-parse", "HEAD")
}

func TestANewWorktreeStartsFromOriginWhenOriginIsAhead(t *testing.T) {
	p, advance := pushed(t)
	remote := advance()
	plan := planned(t, p)
	if note := plan.Fetch(os.Environ()); note != "" {
		t.Fatal(note)
	}
	if head := startsAt(t, plan); head != remote {
		t.Fatalf("HEAD %s, origin %s", head, remote)
	}
	if local := git(t, p, "rev-parse", "main"); local == remote {
		t.Fatal("local main moved")
	}
}

func TestANewWorktreeKeepsLocalCommitsOriginLacks(t *testing.T) {
	p, _ := pushed(t)
	git(t, p, "commit", "-q", "--allow-empty", "-m", "unpushed")
	plan := planned(t, p)
	if note := plan.Fetch(os.Environ()); note != "" {
		t.Fatal(note)
	}
	if head, local := startsAt(t, plan), git(t, p, "rev-parse", "main"); head != local {
		t.Fatalf("HEAD %s, main %s", head, local)
	}
}

func TestADivergedBaseStartsFromLocalWithANote(t *testing.T) {
	p, advance := pushed(t)
	advance()
	git(t, p, "commit", "-q", "--allow-empty", "-m", "unpushed")
	plan := planned(t, p)
	if note := plan.Fetch(os.Environ()); note != "main has diverged from origin, using local main" {
		t.Fatal(note)
	}
	if head, local := startsAt(t, plan), git(t, p, "rev-parse", "main"); head != local {
		t.Fatalf("HEAD %s, main %s", head, local)
	}
}

func TestFetchFallsBackToLocalWithANoteWhenOriginCantHelp(t *testing.T) {
	alone := repo(t)
	unreachable, _ := pushed(t)
	git(t, unreachable, "remote", "set-url", "origin", filepath.Join(t.TempDir(), "gone.git"))
	unpublished, _ := pushed(t)
	git(t, unpublished, "update-ref", "-d", "refs/remotes/origin/main")
	for p, want := range map[string]string{
		alone:       "No remote, using local main",
		unreachable: "Couldn't fetch, using local main",
		unpublished: "No origin/main, using local main",
	} {
		plan := planned(t, p)
		if note := plan.Fetch(os.Environ()); note != want {
			t.Errorf("%q, want %q", note, want)
		}
		if head, local := startsAt(t, plan), git(t, p, "rev-parse", "main"); head != local {
			t.Errorf("HEAD %s, main %s", head, local)
		}
	}
}

func TestFetchLeavesABaseThatIsNotALocalBranchAlone(t *testing.T) {
	p, advance := pushed(t)
	advance()
	plan, err := Prepare(worktreesIn(p, filepath.Join(t.TempDir(), "wt")), p, "calm-otter", "HEAD")
	if err != nil {
		t.Fatal(err)
	}
	if note := plan.Fetch(os.Environ()); note != "" {
		t.Fatal(note)
	}
	if head, at := startsAt(t, plan), git(t, p, "rev-parse", "HEAD"); head != at {
		t.Fatalf("HEAD %s, repo at %s", head, at)
	}
}

func TestABranchAlreadyGoneLeavesTheOthersLostCommitsCounted(t *testing.T) {
	p := repo(t)
	git(t, p, "switch", "-q", "-c", "work")
	git(t, p, "commit", "-q", "--allow-empty", "-m", "unpushed")
	git(t, p, "switch", "-q", "main")
	if got := LostCommits(p, "gone", "work"); got != 1 {
		t.Fatalf("LostCommits = %d, want 1", got)
	}
}

// os.UserHomeDir reads USERPROFILE on Windows.
func setHome(t *testing.T, dir string) {
	t.Setenv("HOME", dir)
	t.Setenv("USERPROFILE", dir)
}

// symlinkFailed skips on Windows, where making a symlink needs Developer Mode or admin.
func symlinkFailed(t *testing.T, err error) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip(err)
	}
	t.Fatal(err)
}
