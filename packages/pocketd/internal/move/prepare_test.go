package move

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestBoatCopiesOnlyItsCopySetAndNeverOverwritesOrFollowsEscapingLinks(t *testing.T) {
	src, from, dst, project := repos(t)
	write(t, from+"/.env", "KEY=1")
	write(t, from+"/.env.local", "KEY=2")
	write(t, from+"/.worktreeinclude", "config/dev.json\n../outside\nbig.bin\nlink\n")
	write(t, from+"/config/dev.json", "{}")
	write(t, from+"/big.bin", strings.Repeat("x", 1100000))
	if err := os.Symlink(from+"/.env", from+"/link"); err != nil {
		t.Fatal(err)
	}
	copied, err := CopyFiles(src, from, dst, project)
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(copied.Copied, ",") != ".env,.env.local,config/dev.json" || len(copied.Skipped) != 3 {
		t.Fatalf("%+v", copied)
	}
	write(t, project+"/.env", "KEEP=1")
	again, err := CopyFiles(src, from, dst, project)
	if err != nil || len(again.Copied) != 0 {
		t.Fatal(again, err)
	}
	if b, _ := os.ReadFile(project + "/.env"); string(b) != "KEEP=1" {
		t.Fatal("overwritten")
	}
}
func TestARefusedBoatCloneUsesTheWholeBranchHistory(t *testing.T) {
	src, from, dst, _ := repos(t)
	into := dst.Home + "/code/fresh"
	cloned, err := CloneProject(src, from, dst, "/missing/origin.git", into, "feat", "s1", false)
	if err != nil {
		t.Fatal(err)
	}
	if cloned.Pushes || git(t, into, "rev-list", "--count", "refs/heads/feat") != "2" || git(t, into, "rev-parse", "--abbrev-ref", "HEAD") != "HEAD" {
		t.Fatal(cloned)
	}
	if _, err = CloneProject(src, from, dst, "/missing/origin.git", into, "feat", "s2", false); err != nil {
		t.Fatal(err)
	}
	if _, err = CloneProject(src, from, dst, "/another/origin.git", into, "feat", "s3", false); err == nil {
		t.Fatal("overwrote another project")
	}
}
func TestTheReposSetupRunsInTheWorktreeAndFailureShowsItsOutput(t *testing.T) {
	src, project, _, _ := repos(t)
	tree, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	write(t, project+"/.zoes/setup.sh", "pwd > where.txt\n")
	if ran, err := Setup(src, project, tree); err != nil || !ran {
		t.Fatal(ran, err)
	}
	if b, _ := os.ReadFile(tree + "/where.txt"); strings.TrimSpace(string(b)) != tree {
		t.Fatal(string(b))
	}
	write(t, project+"/.zoes/config.json", `{"setup":["echo installing", "echo 'no network' >&2", "exit 3"]}`)
	if _, err := Setup(src, project, tree); err == nil || !strings.Contains(err.Error(), "no network") {
		t.Fatal(err)
	}
}

func TestABoatWithoutAnOriginStillGetsTheWholeHistory(t *testing.T) {
	src, from, dst, _ := repos(t)
	git(t, from, "remote", "remove", "origin")
	into := dst.Home + "/fresh"
	cloned, err := CloneProject(src, from, dst, "", into, "feat", "noorigin", false)
	if err != nil || cloned.Pushes {
		t.Fatal(cloned, err)
	}
	if git(t, into, "rev-parse", "feat") != git(t, from, "rev-parse", "feat") || git(t, into, "remote") != "" {
		t.Fatal("history differs")
	}
}
func TestBoatUsesLegacySetupOnlyWhenTheNewConfigHasNoneOfItsFiles(t *testing.T) {
	home := t.TempDir()
	h := testHost(t, home)
	write(t, home+"/.anywhere/setup.sh", "echo legacy > old.txt\n")
	if ran, err := Setup(h, home, home); err != nil || !ran {
		t.Fatal(ran, err)
	}
	write(t, home+"/.zoes/config.json", "{}")
	if ran, err := Setup(h, home, home); err != nil || ran {
		t.Fatal("legacy setup escaped the new config", ran, err)
	}
}
