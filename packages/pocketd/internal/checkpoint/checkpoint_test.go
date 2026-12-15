package checkpoint

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"
)

// isolated keeps the user's git config, hooks and signing out of the tests.
func isolated() []string {
	return append(os.Environ(), "GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_NOSYSTEM=1",
		"GIT_AUTHOR_NAME=t", "GIT_AUTHOR_EMAIL=t@t", "GIT_COMMITTER_NAME=t", "GIT_COMMITTER_EMAIL=t@t",
		// A commit of many files would start a gc in the background that outlives the test's temp dir.
		"GIT_CONFIG_COUNT=2", "GIT_CONFIG_KEY_0=gc.auto", "GIT_CONFIG_VALUE_0=0", "GIT_CONFIG_KEY_1=maintenance.auto", "GIT_CONFIG_VALUE_1=false")
}

var g = Git{Env: isolated}

func sh(t testing.TB, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-C", dir}, args...)...)
	cmd.Env = isolated()
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func write(t testing.TB, dir, path, text string) {
	t.Helper()
	full := filepath.Join(dir, path)
	if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(full, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

func read(t testing.TB, dir, path string) string {
	t.Helper()
	b, err := os.ReadFile(filepath.Join(dir, path))
	if err != nil {
		return "<missing>"
	}
	return string(b)
}

// repo is a repo on main with a committed, an ignored .env, and a staged edit to a: the user's own state.
func repo(t testing.TB) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	sh(t, dir, "init", "-q", "-b", "main")
	write(t, dir, "a", "a\n")
	write(t, dir, ".gitignore", ".env\nnode_modules/\n")
	sh(t, dir, "add", ".")
	sh(t, dir, "commit", "-qm", "init")
	write(t, dir, ".env", "secret\n")
	write(t, dir, "a", "a\nstaged\n")
	sh(t, dir, "add", "a")
	return dir
}

// state is what the user would notice changing: HEAD, the index, the stash and the branch.
func state(t testing.TB, dir string) string {
	t.Helper()
	return strings.Join([]string{sh(t, dir, "rev-parse", "HEAD"), sh(t, dir, "write-tree"),
		sh(t, dir, "stash", "list"), sh(t, dir, "branch", "--show-current"), sh(t, dir, "status", "--porcelain")}, "|")
}

func capture(t testing.TB, dir, ref string) Snapshot {
	t.Helper()
	snap, err := g.Capture(context.Background(), dir, ref, "test")
	if err != nil {
		t.Fatal(err)
	}
	return snap
}

func TestCaptureLeavesHeadIndexStashAndBranchAsTheyWere(t *testing.T) {
	dir := repo(t)
	write(t, dir, "b", "untracked\n")
	before := state(t, dir)
	snap := capture(t, dir, Ref("s1", 1, false))
	if got := state(t, dir); got != before {
		t.Fatalf("state changed:\n%s\n%s", before, got)
	}
	if snap.Head != sh(t, dir, "rev-parse", "HEAD") || snap.Branch != "main" {
		t.Fatalf("snapshot = %+v", snap)
	}
	if got := sh(t, dir, "log", "--format=%s"); strings.Contains(got, "test") {
		t.Fatalf("the checkpoint is in the branch's log: %q", got)
	}
	if got := sh(t, dir, "rev-parse", Ref("s1", 1, false)); got != snap.Commit {
		t.Fatalf("ref = %s, want %s", got, snap.Commit)
	}
}

func TestCaptureTakesUntrackedFilesButNotIgnoredOnes(t *testing.T) {
	dir := repo(t)
	write(t, dir, "b", "untracked\n")
	write(t, dir, "node_modules/dep.js", "x\n")
	snap := capture(t, dir, Ref("s1", 1, false))
	files := strings.Fields(sh(t, dir, "ls-tree", "-r", "--name-only", snap.Commit))
	if !slices.Equal(files, []string{".gitignore", "a", "b"}) {
		t.Fatalf("files = %v", files)
	}
	if got := sh(t, dir, "show", snap.Commit+":a"); got != "a\nstaged" {
		t.Fatalf("a = %q, want the work tree's", got)
	}
}

func TestAnUntrackedFileOverTheLimitIsLeftOutAndReported(t *testing.T) {
	dir := repo(t)
	big := strings.Repeat("x", MaxFile+1)
	write(t, dir, "build/out.bin", big)
	snap := capture(t, dir, Ref("s1", 1, false))
	if !slices.Equal(snap.Skipped, []string{"build/out.bin"}) {
		t.Fatalf("skipped = %v", snap.Skipped)
	}
	if strings.Contains(sh(t, dir, "ls-tree", "-r", "--name-only", snap.Commit), "out.bin") {
		t.Fatal("the large file was captured")
	}
}

func TestAnUnbornBranchCapturesWithNoParent(t *testing.T) {
	dir, _ := filepath.EvalSymlinks(t.TempDir())
	sh(t, dir, "init", "-q", "-b", "main")
	write(t, dir, "a", "a\n")
	snap := capture(t, dir, Ref("s1", 1, false))
	if snap.Head != "" {
		t.Fatalf("head = %q", snap.Head)
	}
	if got := sh(t, dir, "rev-list", "--parents", "-n1", snap.Commit); got != snap.Commit {
		t.Fatalf("parents = %q", got)
	}
}

func TestATurnsChangesCountLinesAndSplitRenames(t *testing.T) {
	dir := repo(t)
	write(t, dir, "old", "one\ntwo\n")
	start := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "a", "a\nstaged\nmore\n")
	os.Rename(filepath.Join(dir, "old"), filepath.Join(dir, "renamed"))
	write(t, dir, "img.png", "\x00\x01\x02")
	end := capture(t, dir, Ref("s1", 1, true))
	changes, err := g.Changes(context.Background(), dir, start.Commit, end.Commit)
	if err != nil {
		t.Fatal(err)
	}
	got := fmt.Sprint(changes)
	want := "[{a 1 0 false} {img.png 0 0 true} {old 0 2 false} {renamed 2 0 false}]"
	if got != want {
		t.Fatalf("changes = %s, want %s", got, want)
	}
}

func TestRestoreBringsBackEditsDeletionsAndNewFilesOnlyAtTheGivenPaths(t *testing.T) {
	dir := repo(t)
	write(t, dir, "keep", "user\n")
	write(t, dir, "gone", "g\n")
	start := capture(t, dir, Ref("s1", 1, false))
	before := state(t, dir)

	// The turn: edits a, deletes gone, adds new/deep/file. The user edits keep meanwhile.
	write(t, dir, "a", "agent\n")
	os.Remove(filepath.Join(dir, "gone"))
	write(t, dir, "new/deep/file", "n\n")
	write(t, dir, "keep", "user edited\n")

	done, err := g.Restore(context.Background(), dir, start.Commit, []string{"a", "gone", "new/deep/file"}, "")
	if err != nil {
		t.Fatal(err)
	}
	if read(t, dir, "a") != "a\nstaged\n" || read(t, dir, "gone") != "g\n" || read(t, dir, "new/deep/file") != "<missing>" {
		t.Fatalf("a=%q gone=%q new=%q", read(t, dir, "a"), read(t, dir, "gone"), read(t, dir, "new/deep/file"))
	}
	if _, err := os.Stat(filepath.Join(dir, "new")); !os.IsNotExist(err) {
		t.Fatal("the emptied folders are still there")
	}
	if read(t, dir, "keep") != "user edited\n" || read(t, dir, ".env") != "secret\n" {
		t.Fatal("a path outside the set changed")
	}
	if !slices.Equal(done.Written, []string{"a", "gone"}) || !slices.Equal(done.Removed, []string{"new/deep/file"}) {
		t.Fatalf("restored = %+v", done)
	}
	write(t, dir, "keep", "user\n")
	if got := state(t, dir); got != before {
		t.Fatalf("state changed:\n%s\n%s", before, got)
	}
}

func TestRestoreBringsBackTheExecBitAndSymlinks(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("no exec bit or symlinks to check")
	}
	dir := repo(t)
	write(t, dir, "run.sh", "#!/bin/sh\n")
	os.Chmod(filepath.Join(dir, "run.sh"), 0o755)
	os.Symlink("a", filepath.Join(dir, "link"))
	start := capture(t, dir, Ref("s1", 1, false))
	os.Chmod(filepath.Join(dir, "run.sh"), 0o644)
	os.Remove(filepath.Join(dir, "link"))
	write(t, dir, "link", "a file now\n")
	if _, err := g.Restore(context.Background(), dir, start.Commit, []string{"run.sh", "link"}, ""); err != nil {
		t.Fatal(err)
	}
	if info, _ := os.Stat(filepath.Join(dir, "run.sh")); info.Mode()&0o100 == 0 {
		t.Fatal("run.sh lost its exec bit")
	}
	if target, err := os.Readlink(filepath.Join(dir, "link")); err != nil || target != "a" {
		t.Fatalf("link = %q, %v", target, err)
	}
}

func TestAFailedRestorePutsEveryPathBackAsItWasBefore(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("folder permissions don't stop a delete on Windows")
	}
	dir := repo(t)
	write(t, dir, "locked/x", "x\n")
	start := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "a", "agent\n")
	write(t, dir, "locked/new", "n\n")
	before := capture(t, dir, Prefix+"s1/rewind")
	os.Chmod(filepath.Join(dir, "locked"), 0o555) // new can't be deleted
	t.Cleanup(func() { os.Chmod(filepath.Join(dir, "locked"), 0o755) })

	_, err := g.Restore(context.Background(), dir, start.Commit, []string{"a", "locked/new"}, before.Commit)
	if err == nil {
		t.Fatal("restore succeeded through a read-only folder")
	}
	if read(t, dir, "a") != "agent\n" || read(t, dir, "locked/new") != "n\n" {
		t.Fatalf("a=%q new=%q: not put back", read(t, dir, "a"), read(t, dir, "locked/new"))
	}
}

func TestSameTellsWhichPathsStillHoldTheCheckpointsContent(t *testing.T) {
	dir := repo(t)
	write(t, dir, "b", "b\n")
	snap := capture(t, dir, Ref("s1", 1, true))
	write(t, dir, "b", "user changed\n")
	write(t, dir, "c", "made after\n")
	same, err := g.Same(context.Background(), dir, snap.Commit, []string{"a", "b", "c", "never"})
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"a": true, "b": false, "c": false, "never": true}
	if fmt.Sprint(same) != fmt.Sprint(want) {
		t.Fatalf("same = %v, want %v", same, want)
	}
}

func TestDeleteRemovesASessionsRefsOnly(t *testing.T) {
	dir := repo(t)
	capture(t, dir, Ref("s1", 1, false))
	capture(t, dir, Ref("s1", 1, true))
	capture(t, dir, Ref("s2", 1, false))
	if err := g.Delete(context.Background(), dir, SessionPrefix("s1")); err != nil {
		t.Fatal(err)
	}
	refs := sh(t, dir, "for-each-ref", "--format=%(refname)", Prefix)
	if refs != Ref("s2", 1, false) {
		t.Fatalf("refs = %q", refs)
	}
}

func TestCapturesOnOneRepoAtOnceAreEachComplete(t *testing.T) {
	dir := repo(t)
	var wg sync.WaitGroup
	errs := make([]error, 8)
	for i := range errs {
		wg.Go(func() {
			_, errs[i] = g.Capture(context.Background(), dir, Ref(fmt.Sprintf("s%d", i), 1, false), "test")
		})
	}
	wg.Wait()
	for i, err := range errs {
		if err != nil {
			t.Fatalf("capture %d: %v", i, err)
		}
		if files := sh(t, dir, "ls-tree", "-r", "--name-only", Ref(fmt.Sprintf("s%d", i), 1, false)); files != ".gitignore\na" {
			t.Fatalf("capture %d holds %q", i, files)
		}
	}
}

func TestARefNameIsValidForAnySessionID(t *testing.T) {
	dir := repo(t)
	for _, id := range []string{"host/abc", "a..b", "x y", "@{", ""} {
		capture(t, dir, Ref(id, 3, true))
	}
}

// A big repo with the user's own work in progress: 20,000 tracked files, 1,200 of them changed.
func TestCaptureOfABigDirtyRepoStaysFast(t *testing.T) {
	if testing.Short() {
		t.Skip("builds a 20,000-file repo")
	}
	dir := repo(t)
	for i := range 20000 {
		write(t, dir, fmt.Sprintf("src/%d/f%d.txt", i%100, i), fmt.Sprintf("line %d\n", i))
	}
	sh(t, dir, "add", ".")
	sh(t, dir, "commit", "-qm", "many")
	for i := range 1200 {
		write(t, dir, fmt.Sprintf("src/%d/f%d.txt", i%100, i), "user edit\n")
	}
	capture(t, dir, Ref("warm", 1, false))
	start := time.Now()
	capture(t, dir, Ref("s1", 1, false))
	took := time.Since(start)
	t.Logf("capture took %v", took)
	if took > time.Second {
		t.Fatalf("capture took %v", took)
	}
}

// upstream is a branch from dir's HEAD, in a worktree of its own, with a commit dated before the test that writes
// path: a commit from elsewhere, as a pull brings in.
func upstream(t testing.TB, dir, path, text string) string {
	t.Helper()
	wt := filepath.Join(t.TempDir(), "upstream")
	sh(t, dir, "worktree", "add", "-q", "-b", "upstream", wt, "HEAD")
	write(t, wt, path, text)
	sh(t, wt, "add", path)
	sh(t, wt, "commit", "-q", "--date=2026-01-01T00:00:00", "-m", "from elsewhere")
	return sh(t, wt, "rev-parse", "HEAD")
}

// dated is sh with the author and committer dates before the test: a commit made before a turn, or elsewhere.
func dated(t testing.TB, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-C", dir}, args...)...)
	cmd.Env = append(isolated(), "GIT_AUTHOR_DATE=2026-01-01T00:00:00", "GIT_COMMITTER_DATE=2026-01-01T00:00:00")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func show(t testing.TB, dir, commit, path string) string {
	t.Helper()
	cmd := exec.Command("git", "-C", dir, "show", commit+":"+path)
	cmd.Env = isolated()
	out, err := cmd.Output()
	if err != nil {
		return "<missing>"
	}
	return string(out)
}

func TestCarryPutsWhatWasUncommittedOnTheCommitsThatCameIn(t *testing.T) {
	dir := repo(t)
	write(t, dir, "b", "b\n")
	snap := capture(t, dir, Ref("s1", 1, false))
	theirs := upstream(t, dir, "c", "c\n")
	got, err := g.Carry(context.Background(), dir, snap, theirs, time.Now())
	if err != nil {
		t.Fatal(err)
	}
	if got.Commit == snap.Commit || got.Head != theirs || sh(t, dir, "rev-parse", got.Commit+"^") != theirs {
		t.Fatalf("%+v, from %+v on %s", got, snap, theirs)
	}
	for path, want := range map[string]string{"a": "a\nstaged\n", "b": "b\n", "c": "c\n", ".env": "<missing>"} {
		if have := show(t, dir, got.Commit, path); have != want {
			t.Fatalf("%s = %q, want %q", path, have, want)
		}
	}
}

func TestCarryLeavesTheCommitsMadeSinceAndGoingBackAlone(t *testing.T) {
	dir := repo(t)
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-qm", "made in the turn")
	own := sh(t, dir, "rev-parse", "HEAD")
	for _, to := range []string{own, snap.Head, ""} {
		got, err := g.Carry(context.Background(), dir, snap, to, since)
		if err != nil || got.Commit != snap.Commit || got.Head != snap.Head {
			t.Fatalf("to %q: %+v %v", to, got, err)
		}
	}
	sh(t, dir, "commit", "-q", "--allow-empty", "-m", "second")
	back := sh(t, dir, "rev-parse", "HEAD~2")
	if got, err := g.Carry(context.Background(), dir, Snapshot{Commit: snap.Commit, Head: own}, back, since); err != nil || got.Commit != snap.Commit {
		t.Fatalf("HEAD going back carried: %+v %v", got, err)
	}
}

func TestCarryUnderAMergeMadeSinceTakesWhatTheMergeBroughtButNotTheCommitsUnderIt(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	theirs := upstream(t, dir, "c", "c\n")
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-qm", "made in the turn")
	sh(t, dir, "merge", "-q", "--no-edit", "upstream")
	merge := sh(t, dir, "rev-parse", "HEAD")
	if sh(t, dir, "rev-parse", merge+"^2") != theirs {
		t.Fatal("the merge isn't of upstream")
	}
	got, err := g.Carry(context.Background(), dir, snap, merge, since)
	if err != nil {
		t.Fatal(err)
	}
	if show(t, dir, got.Commit, "c") != "c\n" || show(t, dir, got.Commit, "own") != "<missing>" {
		t.Fatalf("%+v: c=%q own=%q", got, show(t, dir, got.Commit, "c"), show(t, dir, got.Commit, "own"))
	}
	if n := sh(t, dir, "rev-list", "--count", merge, "--not", got.Head); n != "2" {
		t.Fatalf("%s commits past the carried head, want the one made in the turn and the merge", n)
	}
}

func TestCarryLeavesWhatAnAmendMadeSinceToTheTurn(t *testing.T) {
	dir := repo(t)
	dated(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-q", "--amend", "--no-edit")
	got, err := g.Carry(context.Background(), dir, snap, sh(t, dir, "rev-parse", "HEAD"), since)
	if err != nil || got.Commit != snap.Commit || got.Head != snap.Head {
		t.Fatalf("the amend was carried: %+v from %+v, %v", got, snap, err)
	}
}

func TestCarryLeavesWhatAnAmendOfTheRootMadeSinceToTheTurn(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "reset", "-q")
	dated(t, dir, "commit", "-q", "--amend", "--no-edit", "--reset-author")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-q", "--amend", "--no-edit")
	got, err := g.Carry(context.Background(), dir, snap, sh(t, dir, "rev-parse", "HEAD"), since)
	if err != nil || got.Commit != snap.Commit {
		t.Fatalf("the amend of the root was carried: %+v from %+v, %v", got, snap, err)
	}
}

func TestCarryLeavesACommitCherryPickedSinceAndTheCommitsUnderItToTheTurn(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "commit", "-qm", "staged a")
	theirs := upstream(t, dir, "c", "c\n")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-qm", "made in the turn")
	sh(t, dir, "cherry-pick", theirs)
	got, err := g.Carry(context.Background(), dir, snap, sh(t, dir, "rev-parse", "HEAD"), since)
	if err != nil || got.Commit != snap.Commit {
		t.Fatalf("own=%q c=%q: %+v from %+v, %v", show(t, dir, got.Commit, "own"), show(t, dir, got.Commit, "c"), got, snap, err)
	}
}

func TestCarryTakesACommitThatCameInAndWasAmendedSinceAsComingInButNotTheAmend(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "commit", "-qm", "staged a")
	upstream(t, dir, "c", "c\n")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	sh(t, dir, "merge", "-q", "--ff-only", "upstream")
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-q", "--amend", "--no-edit")
	amend := sh(t, dir, "rev-parse", "HEAD")
	got, err := g.Carry(context.Background(), dir, snap, amend, since)
	if err != nil || show(t, dir, got.Commit, "c") != "c\n" || show(t, dir, got.Commit, "own") != "<missing>" {
		t.Fatalf("%+v %v: c=%q own=%q", got, err, show(t, dir, got.Commit, "c"), show(t, dir, got.Commit, "own"))
	}
	if n := sh(t, dir, "rev-list", "--count", amend, "--not", got.Head); n != "1" {
		t.Fatalf("%s commits past the carried head, want the amend alone", n)
	}
}

func TestCarryTakesARebaseAmendedSinceAsComingInButNotTheAmend(t *testing.T) {
	dir := repo(t)
	theirs := upstream(t, dir, "c", "c\n")
	dated(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	sh(t, dir, "rebase", "-q", theirs)
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-q", "--amend", "--no-edit")
	got, err := g.Carry(context.Background(), dir, snap, sh(t, dir, "rev-parse", "HEAD"), since)
	if err != nil || show(t, dir, got.Commit, "a") != "a\nstaged\n" || show(t, dir, got.Commit, "c") != "c\n" || show(t, dir, got.Commit, "own") != "<missing>" {
		t.Fatalf("%+v %v: a=%q c=%q own=%q", got, err, show(t, dir, got.Commit, "a"), show(t, dir, got.Commit, "c"), show(t, dir, got.Commit, "own"))
	}
}

func TestCarryTakesARebaseOfCommitsFromBeforeAsComingIn(t *testing.T) {
	dir := repo(t)
	theirs := upstream(t, dir, "c", "c\n")
	dated(t, dir, "commit", "-qm", "staged a")
	write(t, dir, "b", "b\n")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	sh(t, dir, "rebase", "-q", theirs)
	rebased := sh(t, dir, "rev-parse", "HEAD")
	got, err := g.Carry(context.Background(), dir, snap, rebased, since)
	if err != nil || got.Head != rebased {
		t.Fatalf("%+v %v", got, err)
	}
	for path, want := range map[string]string{"a": "a\nstaged\n", "b": "b\n", "c": "c\n"} {
		if have := show(t, dir, got.Commit, path); have != want {
			t.Fatalf("%s = %q, want %q", path, have, want)
		}
	}
}

func TestCarryTakesARebaseWhoseConflictWasResolvedAsComingIn(t *testing.T) {
	dir := repo(t)
	theirs := upstream(t, dir, "a", "a\nfrom elsewhere\n")
	dated(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	cmd := exec.Command("git", "-C", dir, "rebase", "-q", theirs)
	cmd.Env = isolated()
	if cmd.Run() == nil {
		t.Fatal("the rebase didn't conflict")
	}
	write(t, dir, "a", "a\nstaged\nfrom elsewhere\n")
	sh(t, dir, "add", "a")
	cmd = exec.Command("git", "-C", dir, "rebase", "--continue")
	cmd.Env = append(isolated(), "GIT_EDITOR=true")
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("%v\n%s", err, out)
	}
	rebased := sh(t, dir, "rev-parse", "HEAD")
	got, err := g.Carry(context.Background(), dir, snap, rebased, since)
	if err != nil || got.Head != rebased || show(t, dir, got.Commit, "a") != "a\nstaged\nfrom elsewhere\n" {
		t.Fatalf("%+v %v: a=%q", got, err, show(t, dir, got.Commit, "a"))
	}
}

func TestCarryUnderAMergeMadeSinceLeavesWhatTheMergeItselfChangedToTheTurn(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	upstream(t, dir, "c", "c\n")
	sh(t, dir, "merge", "-q", "--no-ff", "--no-commit", "upstream")
	write(t, dir, "edit", "made in the merge\n")
	sh(t, dir, "add", "edit")
	sh(t, dir, "commit", "-q", "--no-edit")
	merge := sh(t, dir, "rev-parse", "HEAD")
	got, err := g.Carry(context.Background(), dir, snap, merge, since)
	if err != nil || show(t, dir, got.Commit, "c") != "c\n" || show(t, dir, got.Commit, "edit") != "<missing>" {
		t.Fatalf("%+v %v: c=%q edit=%q", got, err, show(t, dir, got.Commit, "c"), show(t, dir, got.Commit, "edit"))
	}
	if n := sh(t, dir, "rev-list", "--count", merge, "--not", got.Head); n != "1" {
		t.Fatalf("%s commits past the carried head, want the merge alone", n)
	}
}

func TestCarryUnderAMergeMadeSinceLeavesTheCommitsMadeSinceOnItsOtherParentsToTheTurn(t *testing.T) {
	dir := repo(t)
	sh(t, dir, "commit", "-qm", "staged a")
	since := time.Now()
	snap := capture(t, dir, Ref("s1", 1, false))
	sh(t, dir, "switch", "-q", "-c", "feature")
	write(t, dir, "own", "own\n")
	sh(t, dir, "add", "own")
	sh(t, dir, "commit", "-qm", "made in the turn")
	sh(t, dir, "switch", "-q", "main")
	sh(t, dir, "merge", "-q", "--no-ff", "--no-edit", "feature")
	merge := sh(t, dir, "rev-parse", "HEAD")
	got, err := g.Carry(context.Background(), dir, snap, merge, since)
	if err != nil || show(t, dir, got.Commit, "own") != "<missing>" {
		t.Fatalf("%+v %v: own=%q", got, err, show(t, dir, got.Commit, "own"))
	}
	if n := sh(t, dir, "rev-list", "--count", merge, "--not", got.Head); n != "2" {
		t.Fatalf("%s commits past the carried head, want the one made in the turn and the merge", n)
	}
}

func TestCarryReportsUncommittedLinesTheCommitsThatCameInChangedToo(t *testing.T) {
	dir := repo(t)
	snap := capture(t, dir, Ref("s1", 1, false))
	theirs := upstream(t, dir, "a", "a\nother\n")
	if got, err := g.Carry(context.Background(), dir, snap, theirs, time.Now()); !errors.Is(err, ErrConflict) {
		t.Fatalf("%+v %v", got, err)
	}
}
