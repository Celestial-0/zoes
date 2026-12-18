package move

import (
	"errors"
	"fmt"
	"os"
	"slices"
	"strings"
	"sync"
	"testing"

	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/worktree"
)

func TestATaskReceivesOnlyMissingCommitsAndTheCallersUncommittedCode(t *testing.T) {
	src, cwd, dst, project := repos(t)
	write(t, cwd+"/a.txt", "uncommitted\n")
	before := git(t, cwd, "status", "--porcelain")
	p, err := PackFor(src, cwd, dst, project, "task1")
	if err != nil {
		t.Fatal(err)
	}
	base := git(t, project, "rev-parse", "HEAD")
	if !strings.Contains(string(p.Bundle[:min(len(p.Bundle), 512)]), "-"+base) {
		t.Fatal("destination history not excluded")
	}
	placed, err := PlaceTask(dst, project, "task1", p)
	if err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(placed.Path + "/a.txt")
	if err != nil || string(data) != "uncommitted\n" {
		t.Fatalf("%q %v", data, err)
	}
	if git(t, cwd, "status", "--porcelain") != before {
		t.Fatal("caller index changed")
	}
}

func TestATasksWorktreeStaysOffTheSidebarUntilTracked(t *testing.T) {
	src, cwd, dst, project := repos(t)
	p, err := PackFor(src, cwd, dst, project, "hidden1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(dst, project, "hidden1", p)
	if err != nil {
		t.Fatal(err)
	}
	if listed(t, project, placed.Path, registry.File{}) {
		t.Fatal("task worktree listed")
	}
	if !listed(t, project, placed.Path, registry.File{Tracked: []string{placed.Path}}) {
		t.Fatal("tracked task worktree not listed")
	}
}

func listed(t *testing.T, project, tree string, f registry.File) bool {
	t.Helper()
	ws, err := worktree.List(project)
	if err != nil {
		t.Fatal(err)
	}
	return slices.ContainsFunc(worktree.Listed(f, ws), func(w proto.Worktree) bool { return w.Path == tree })
}

func TestATaskReturnsABranchWithoutMergingAndRemovesItsWorktree(t *testing.T) {
	src, cwd, dst, project := repos(t)
	write(t, cwd+"/a.txt", "caller edit\n")
	p, err := PackFor(src, cwd, dst, project, "result1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(dst, project, "result1", p)
	if err != nil {
		t.Fatal(err)
	}
	write(t, placed.Path+"/new.txt", "task result\n")
	before := git(t, cwd, "rev-parse", "HEAD")
	branch, err := ReturnTask(src, cwd, dst, placed, p, "desktop-tests", "result1")
	if err != nil {
		t.Fatal(err)
	}
	if branch != "zoes/task-desktop-tests" || git(t, cwd, "show", branch+":new.txt") != "task result" {
		t.Fatal(branch)
	}
	if git(t, cwd, "rev-parse", "HEAD") != before {
		t.Fatal("result merged")
	}
	if _, err = os.Stat(placed.Path); !os.IsNotExist(err) {
		t.Fatalf("worktree retained: %v", err)
	}
}

func TestATaskWithNoChangesReturnsNoBranch(t *testing.T) {
	src, cwd, dst, project := repos(t)
	write(t, cwd+"/a.txt", "caller edit\n")
	p, err := PackFor(src, cwd, dst, project, "same1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(dst, project, "same1", p)
	if err != nil {
		t.Fatal(err)
	}
	branch, err := ReturnTask(src, cwd, dst, placed, p, "same", "same1")
	if err != nil || branch != "" {
		t.Fatalf("%q %v", branch, err)
	}
}

func TestAFailedFetchKeepsTheTaskWorktree(t *testing.T) {
	src, cwd, dst, project := repos(t)
	p, err := PackFor(src, cwd, dst, project, "keep1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(dst, project, "keep1", p)
	if err != nil {
		t.Fatal(err)
	}
	write(t, placed.Path+"/new.txt", "result\n")
	git(t, cwd, "branch", "zoes")
	if _, err = ReturnTask(src, cwd, dst, placed, p, "keep", "keep1"); err == nil || !strings.Contains(err.Error(), "Fetch result") {
		t.Fatal("fetch succeeded")
	}
	if _, err = os.Stat(placed.Path); err != nil {
		t.Fatal("worktree lost", err)
	}
	if !listed(t, project, placed.Path, registry.File{}) {
		t.Fatal("the kept worktree, holding the task's work, isn't listed")
	}
}

func TestTaskNamesCannotBecomePathsOrGitOptions(t *testing.T) {
	for _, name := range []string{"../evil", "--all", "a:b", "a.lock", "a..b", "a/b", ""} {
		if _, err := TaskBranch(name); err == nil {
			t.Fatalf("accepted %q", name)
		}
	}
}

func TestPackingDoesNotWriteIntoTheSharedLoginEnvironment(t *testing.T) {
	src, cwd, _, _ := repos(t)
	env := os.Environ()
	backing := make([]string, len(env)+8)
	copy(backing, env)
	for i := len(env); i < len(backing); i++ {
		backing[i] = "unchanged"
	}
	h := Local(src.Home, src.Shared, func() []string { return backing[:len(env)] })
	if _, err := PackTree(h, cwd, "environment"); err != nil {
		t.Fatal(err)
	}
	for _, s := range backing[len(env):] {
		if s != "unchanged" {
			t.Fatal("packing changed the shared login environment")
		}
	}
}

func TestAHostCannotSupplyABranchOrObjectNameThatChangesTheGitArguments(t *testing.T) {
	for _, branch := range []string{"--all", "a:b", "a..b", "a\nbranch", "a@{1}", "../main"} {
		if validBranch(branch) {
			t.Fatalf("accepted %q", branch)
		}
	}
	for _, oid := range []string{"HEAD", "--all", "a:b", strings.Repeat("z", 40)} {
		if validOID(oid) {
			t.Fatal(oid)
		}
	}
}

func TestATaskSendsOnlyItsSnapshotWhenTheHostAlreadyHasTheCallersCommit(t *testing.T) {
	src, cwd, dst, project := repos(t)
	git(t, project, "fetch", "-q", cwd, "refs/heads/feat:refs/heads/already")
	write(t, cwd+"/a.txt", "only uncommitted\n")
	p, err := PackFor(src, cwd, dst, project, "snapshot-only")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(dst, project, "snapshot-only", p)
	if err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(placed.Path + "/a.txt")
	if err != nil || string(data) != "only uncommitted\n" {
		t.Fatalf("%s %v", data, err)
	}
}

func TestALocalTaskReturnsCommitsAlreadyInTheCallersRepository(t *testing.T) {
	src, cwd, _, _ := repos(t)
	p, err := PackFor(src, cwd, src, cwd, "local1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := PlaceTask(src, cwd, "local1", p)
	if err != nil {
		t.Fatal(err)
	}
	write(t, placed.Path+"/local.txt", "local result\n")
	git(t, placed.Path, "add", ".")
	git(t, placed.Path, "commit", "-qm", "task")
	branch, err := ReturnTask(src, cwd, src, placed, p, "local-tests", "local1")
	if err != nil {
		t.Fatal(err)
	}
	if branch != "zoes/task-local-tests" || git(t, cwd, "show", branch+":local.txt") != "local result" {
		t.Fatal(branch)
	}
}

func TestATaskCannotStartWhenItsCodeCannotBeSent(t *testing.T) {
	src, cwd, dst, project := repos(t)
	p, err := PackFor(src, cwd, dst, project, "send1")
	if err != nil {
		t.Fatal(err)
	}
	write(t, dst.Shared+"/move", "not a folder")
	if _, err = PlaceTask(dst, project, "send1", p); err == nil || !strings.Contains(err.Error(), "Send caller's code") {
		t.Fatal(err)
	}
	if _, err = os.Stat(dst.Shared + "/worktrees/tasks/send1"); !os.IsNotExist(err) {
		t.Fatal("task worktree created", err)
	}
	if git(t, project, "branch", "--show-current") != "main" {
		t.Fatal("ran on other code")
	}
}

func TestTenTasksPlacedAtOnceIntoOneProjectAllGetTheirWorktree(t *testing.T) {
	src, cwd, dst, project := repos(t)
	packs := make([]Pack, 10)
	for i := range packs {
		var err error
		if packs[i], err = PackFor(src, cwd, dst, project, fmt.Sprintf("many%d", i)); err != nil {
			t.Fatal(err)
		}
	}
	errs := make([]error, len(packs))
	var wg sync.WaitGroup
	for i, p := range packs {
		wg.Go(func() { _, errs[i] = PlaceTask(dst, project, fmt.Sprintf("many%d", i), p) })
	}
	wg.Wait()
	if err := errors.Join(errs...); err != nil {
		t.Fatal(err)
	}
}
