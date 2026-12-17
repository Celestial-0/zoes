package move

import (
	"os"
	"strings"
	"testing"
)

func TestTheHostWorktreeHasTheBranchAndChangesLeftUncommitted(t *testing.T) {
	h, src, dst, project := repos(t)
	write(t, src+"/a.txt", "three\n")
	write(t, src+"/new.txt", "new\n")
	p, err := PackTree(h, src, "h1")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Send(dst, p, "h1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "feat", file, p)
	if err != nil {
		t.Fatal(err)
	}
	if !placed.MadeBranch || git(t, placed.Path, "rev-parse", "HEAD") != p.Tip || git(t, placed.Path, "symbolic-ref", "--short", "HEAD") != "feat" {
		t.Fatalf("%+v", placed)
	}
	if !strings.Contains(git(t, placed.Path, "status", "--porcelain"), "?? new.txt") {
		t.Fatal("changes lost")
	}
	if _, err := os.Stat(file); !os.IsNotExist(err) {
		t.Fatal("bundle left")
	}
	Undo(dst, placed)
	if _, err := os.Stat(placed.Path); !os.IsNotExist(err) {
		t.Fatal("worktree left")
	}
	if git(t, project, "branch", "--list", "feat") != "" {
		t.Fatal("branch left")
	}
}
func TestATakenFolderNameGetsANumber(t *testing.T) {
	h, src, dst, project := repos(t)
	write(t, dst.Shared+"/worktrees/app/feat/a", "taken")
	p, err := PackTree(h, src, "t1")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Send(dst, p, "t1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "feat", file, p)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasSuffix(placed.Path, "/feat-2") {
		t.Fatal(placed.Path)
	}
}
func TestAHostBehindOriginFetchesWhatTheBundleBuildsOn(t *testing.T) {
	h, src, dst, project := repos(t)
	git(t, src, "checkout", "-q", "main")
	write(t, src+"/m.txt", "m")
	git(t, src, "add", ".")
	git(t, src, "commit", "-qm", "main moved")
	git(t, src, "push", "-q", "origin", "main")
	git(t, src, "checkout", "-qb", "late")
	write(t, src+"/l.txt", "l")
	git(t, src, "add", ".")
	git(t, src, "commit", "-qm", "late")
	p, err := PackTree(h, src, "b1")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Send(dst, p, "b1")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "late", file, p)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(placed.Path + "/m.txt"); err != nil {
		t.Fatal(err)
	}
}
func TestAWorktreeThatFailsToOpenTakesBackItsBranch(t *testing.T) {
	h, src, dst, project := repos(t)
	write(t, dst.Shared+"/worktrees", "blocked")
	p, err := PackTree(h, src, "f1")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Send(dst, p, "f1")
	if err != nil {
		t.Fatal(err)
	}
	if _, err = Place(dst, project, "", "feat", file, p); err == nil {
		t.Fatal("opened")
	}
	if git(t, project, "branch", "--list", "feat") != "" {
		t.Fatal("branch left")
	}
}
func TestWirePathsCannotTraverseOrHideWindowsTraversal(t *testing.T) {
	for _, p := range []string{"../x", "/a/../x", `C:\a\..\x`, "/a\x00x", "relative"} {
		if ValidPath(p) {
			t.Fatal(p)
		}
	}
	for _, p := range []string{"/a/b", "C:/Users/me/app", `C:\Users\me\app`} {
		if !ValidPath(p) {
			t.Fatal(p)
		}
	}
}

func TestTheOldFolderFingerprintIncludesIgnoredFilesAndLeavesGitScratchOut(t *testing.T) {
	h, src, _, _ := repos(t)
	write(t, src+"/.gitignore", ".env\n")
	write(t, src+"/.env", "old")
	before, err := Fingerprint(h, src)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = PackTree(h, src, "fingerprint-test"); err != nil {
		t.Fatal(err)
	}
	after, err := Fingerprint(h, src)
	if err != nil || after != before {
		t.Fatal("git scratch changed fingerprint", err)
	}
	write(t, src+"/.env", "new")
	changed, err := Fingerprint(h, src)
	if err != nil || changed == before {
		t.Fatal("ignored edit missed", err)
	}
}

func TestPlacementResumesAfterGitAddedTheWorktreeBeforeTheMarkerWasWritten(t *testing.T) {
	src, from, dst, project := repos(t)
	p, err := PackTree(src, from, "reserved")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Send(dst, p, "reserved")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "reserved", file, p)
	if err != nil {
		t.Fatal(err)
	}
	dir := git(t, placed.Path, "rev-parse", "--absolute-git-dir")
	if err = os.Remove(dir + "/zoes-move"); err != nil {
		t.Fatal(err)
	}
	write(t, placed.Path+".zoes-move", p.Carry)
	file, err = Send(dst, p, "reserved")
	if err != nil {
		t.Fatal(err)
	}
	resumed, err := PlaceAt(dst, project, placed.Path, file, p)
	if err != nil || resumed.Path != placed.Path {
		t.Fatal(resumed, err)
	}
}

func TestRetryingPlacementRemovesFilesDeletedAtTheSourceAndKeepsDestinationFiles(t *testing.T) {
	h, src, dst, project := repos(t)
	write(t, src+"/old/file.txt", "old\n")
	p, err := PackTree(h, src, "retry")
	if err != nil {
		t.Fatal(err)
	}
	bundle, err := Send(dst, p, "retry")
	if err != nil {
		t.Fatal(err)
	}
	placed, err := Place(dst, project, "", "retry", bundle, p)
	if err != nil {
		t.Fatal(err)
	}
	write(t, placed.Path+"/old/user.txt", "user\n")
	write(t, placed.Path+"/.gitignore", "ignored.txt\n")
	write(t, placed.Path+"/ignored.txt", "ignored\n")
	if err = os.Remove(src + "/old/file.txt"); err != nil {
		t.Fatal(err)
	}
	p, err = PackTree(h, src, "retry")
	if err != nil {
		t.Fatal(err)
	}
	bundle, err = Send(dst, p, "retry")
	if err != nil {
		t.Fatal(err)
	}
	if _, err = PlaceAt(dst, project, placed.Path, bundle, p); err != nil {
		t.Fatal(err)
	}
	if _, err = os.Stat(placed.Path + "/old/file.txt"); !os.IsNotExist(err) {
		t.Error("retry retained a file deleted at the source", err)
	}
	for file, want := range map[string]string{"old/user.txt": "user\n", ".gitignore": "ignored.txt\n", "ignored.txt": "ignored\n"} {
		got, err := os.ReadFile(placed.Path + "/" + file)
		if err != nil || string(got) != want {
			t.Errorf("destination file %s changed: %q, %v", file, got, err)
		}
	}
}
func TestAThreadIsPlacedAtItsFolderAgainOnARerunAndNeverOverAnotherFolder(t *testing.T) {
	h, src, dst, _ := repos(t)
	write(t, src+"/new.txt", "new\n")
	folder := dst.Shared + "/sessions/calm-river"
	place := func(want string) {
		t.Helper()
		p, err := packTree(h, src, "r1", []string{})
		if err != nil {
			t.Fatal(err)
		}
		file, err := Send(dst, p, "r1")
		if err != nil {
			t.Fatal(err)
		}
		placed, err := PlaceHere(dst, folder, file, p)
		if err != nil {
			t.Fatal(err)
		}
		if placed.Path != folder || git(t, folder, "rev-parse", "HEAD") != p.Tip || git(t, folder, "symbolic-ref", "--short", "HEAD") != p.Branch || git(t, folder, "status", "--porcelain") != want {
			t.Fatalf("%+v %q", placed, git(t, folder, "status", "--porcelain"))
		}
	}
	place("?? new.txt")
	if err := os.Remove(src + "/new.txt"); err != nil {
		t.Fatal(err)
	}
	place("")

	p, err := packTree(h, src, "r1", []string{})
	if err != nil {
		t.Fatal(err)
	}
	unmarked := dst.Shared + "/sessions/unmarked"
	git(t, dst.Shared, "init", "-q", unmarked)
	file, err := Send(dst, p, "r1")
	if err != nil {
		t.Fatal(err)
	}
	if _, err = PlaceHere(dst, unmarked, file, p); err == nil {
		t.Fatal("took an empty repository this move never claimed")
	}
	write(t, unmarked+".zoes-move", p.Carry)
	if _, err = PlaceHere(dst, unmarked, file, p); err != nil {
		t.Fatal("a crash before the mark blocks the rerun:", err)
	}
	other := dst.Shared + "/sessions/other"
	write(t, other+"/theirs.md", "theirs\n")
	if file, err = Send(dst, p, "r1"); err != nil {
		t.Fatal(err)
	}
	if _, err = PlaceHere(dst, other, file, p); err == nil {
		t.Fatal("placed over another folder")
	}
	claimed := dst.Shared + "/sessions/claimed"
	write(t, claimed+".zoes-move", "refs/anywhere/handoff/another")
	if _, err = PlaceHere(dst, claimed, file, p); err == nil {
		t.Fatal("placed into a folder another move claimed")
	}
	if got, err := freeFolder(dst, claimed, p.Carry); err != nil || got != claimed+"-2" {
		t.Fatal(got, err)
	}
	if got, err := freeFolder(dst, folder, p.Carry); err != nil || got != folder {
		t.Fatal("a retried move takes another folder:", got, err)
	}
}
