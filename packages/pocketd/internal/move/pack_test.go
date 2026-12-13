package move

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func git(t *testing.T, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"}, args...)...)
	cmd.Dir = dir
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v: %s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}
func write(t *testing.T, file, text string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(file), 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(text), 0600); err != nil {
		t.Fatal(err)
	}
}
func repos(t *testing.T) (*Host, string, *Host, string) {
	t.Helper()
	root, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	origin, src, dst := root+"/origin.git", root+"/mac/app", root+"/host/code/app"
	git(t, root, "init", "--bare", "-q", origin)
	if err := os.MkdirAll(filepath.Dir(src), 0700); err != nil {
		t.Fatal(err)
	}
	git(t, root, "clone", "-q", origin, src)
	write(t, src+"/a.txt", "one\n")
	git(t, src, "add", ".")
	git(t, src, "commit", "-qm", "one")
	git(t, src, "push", "-qu", "origin", "main")
	if err := os.MkdirAll(filepath.Dir(dst), 0700); err != nil {
		t.Fatal(err)
	}
	git(t, root, "clone", "-q", origin, dst)
	git(t, src, "checkout", "-qb", "feat")
	write(t, src+"/a.txt", "two\n")
	git(t, src, "commit", "-qam", "two")
	return testHost(t, root+"/mac"), src, testHost(t, root+"/host"), dst
}
func TestACleanWorktreePacksItsBranchWithoutAWipCommit(t *testing.T) {
	h, src, _, _ := repos(t)
	p, err := PackTree(h, src, "c1")
	if err != nil {
		t.Fatal(err)
	}
	if p.Branch != "feat" || p.Wip != "" || len(p.Bundle) == 0 {
		t.Fatalf("%+v", p)
	}
	if git(t, src, "for-each-ref", "refs/anywhere") != "" {
		t.Fatal("carry ref left")
	}
}
func TestUncommittedAndUntrackedChangesTravelWithoutChangingTheSourceIndex(t *testing.T) {
	h, src, _, _ := repos(t)
	write(t, src+"/a.txt", "three\n")
	write(t, src+"/new.txt", "new\n")
	git(t, src, "add", "a.txt")
	before := git(t, src, "status", "--porcelain")
	p, err := PackTree(h, src, "d1")
	if err != nil {
		t.Fatal(err)
	}
	if git(t, src, "show", p.Wip+":new.txt") != "new" || git(t, src, "status", "--porcelain") != before {
		t.Fatal("snapshot changed the source")
	}
}
func TestAPushedBranchStillCarriesItsLastCommitAndUncommittedFiles(t *testing.T) {
	h, src, _, _ := repos(t)
	git(t, src, "push", "-q", "origin", "feat")
	write(t, src+"/a.txt", "three\n")
	p, err := PackTree(h, src, "p1")
	if err != nil {
		t.Fatal(err)
	}
	file := t.TempDir() + "/p.bundle"
	if err := os.WriteFile(file, p.Bundle, 0600); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(git(t, src, "bundle", "list-heads", file), "refs/heads/feat") {
		t.Fatal("branch missing")
	}
}
func TestADetachedWorktreeDoesNotPack(t *testing.T) {
	h, src, _, _ := repos(t)
	git(t, src, "checkout", "-q", "--detach")
	if _, err := PackTree(h, src, "x1"); err == nil {
		t.Fatal("detached HEAD packed")
	}
}
func TestIgnoredFilesNeverTravelInAnSSHBundle(t *testing.T) {
	h, src, dst, project := repos(t)
	write(t, src+"/.gitignore", ".env*\n")
	write(t, src+"/.env", "SECRET=1")
	p, err := PackTree(h, src, "i1")
	if err != nil {
		t.Fatal(err)
	}
	bundle, err := Send(dst, p, "i1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "feat", bundle, p)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(placed.Path + "/.env"); !os.IsNotExist(err) {
		t.Fatal("ignored file sent")
	}
}

func testHost(t *testing.T, home string) *Host {
	t.Helper()
	fake := home + "/.move-test-bin"
	write(t, fake+"/claude", "#!/bin/sh\nexit 1\n")
	if err := os.Chmod(fake+"/claude", 0700); err != nil {
		t.Fatal(err)
	}
	return Local(home, home+"/.zoes", func() []string {
		return append(os.Environ(), "PATH="+fake+":"+os.Getenv("PATH"), "HOME="+home, "CODEX_HOME="+home+"/.codex", "CLAUDE_CONFIG_DIR="+home+"/.claude")
	})
}

func TestPackingClearsOldScratchAndLeavesAYoungerPackAlone(t *testing.T) {
	h, src, _, _ := repos(t)
	dir := h.Shared + "/move"
	write(t, dir+"/quit.pack", "quit")
	write(t, dir+"/other.pack", "busy")
	old := time.Now().Add(-2 * time.Hour)
	if err := os.Chtimes(dir+"/quit.pack", old, old); err != nil {
		t.Fatal(err)
	}
	if _, err := PackTree(h, src, "tidy"); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(dir + "/quit.pack"); !os.IsNotExist(err) {
		t.Fatal("old scratch left")
	}
	if _, err := os.Stat(dir + "/other.pack"); err != nil {
		t.Fatal("active pack removed", err)
	}
}
