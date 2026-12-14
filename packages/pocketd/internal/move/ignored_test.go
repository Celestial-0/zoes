package move

import (
	"fmt"
	"os"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func paths(files []proto.IgnoredFile) string {
	var out []string
	for _, f := range files {
		out = append(out, fmt.Sprintf("%s:%d", f.Path, f.Size))
	}
	return strings.Join(out, ",")
}

func TestTheIgnoredListHoldsTheDefaultFilesAndWhatGitIgnoresNotWholeFoldersOrLinks(t *testing.T) {
	src, from, _, _ := repos(t)
	write(t, from+"/.gitignore", ".env*\nsecrets/\n*.local\nnode_modules/\n")
	write(t, from+"/.env", "KEY=1")
	write(t, from+"/.env.local", "K=22")
	write(t, from+"/.worktreeinclude", "config/dev.json\nmissing.txt\ndir\nlink\n../outside\n")
	write(t, from+"/config/dev.json", "{}")
	write(t, from+"/dir/inner.txt", "x")
	write(t, from+"/notes.local", "abc")
	write(t, from+"/apps/web/cache.local", "abcd")
	write(t, from+"/secrets/key.pem", "k")
	write(t, from+"/node_modules/pkg/index.js", "x")
	write(t, from+"/a-tracked.txt", "t")
	git(t, from, "add", "a-tracked.txt", ".gitignore")
	if err := os.Symlink(from+"/.env", from+"/link"); err != nil {
		t.Fatal(err)
	}
	got, err := Ignored(src, from)
	if err != nil {
		t.Fatal(err)
	}
	if want := ".env:5,.env.local:4,apps/web/cache.local:4,config/dev.json:2,notes.local:3"; paths(got) != want {
		t.Fatalf("got  %s\nwant %s", paths(got), want)
	}
}

func TestTheIgnoredListAndTheDefaultCopyAgreeOnTheDefaultFiles(t *testing.T) {
	src, from, dst, project := repos(t)
	write(t, from+"/.env", "KEY=1")
	write(t, from+"/.worktreeinclude", "config/dev.json\n")
	write(t, from+"/config/dev.json", "{}")
	listed, err := Ignored(src, from)
	if err != nil {
		t.Fatal(err)
	}
	copied, err := CopyFiles(src, from, dst, project)
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, f := range listed {
		names = append(names, f.Path)
	}
	if strings.Join(names, ",") != strings.Join(copied.Copied, ",") {
		t.Fatalf("listed %v, copied %v", names, copied.Copied)
	}
}

func TestTheIgnoredListMarksTheFilesAMoveCarriesByDefault(t *testing.T) {
	src, from, _, _ := repos(t)
	write(t, from+"/.gitignore", ".env\n*.local\nconfig/\n")
	write(t, from+"/.env", "KEY=1")
	write(t, from+"/.worktreeinclude", "config/dev.json\n")
	write(t, from+"/config/dev.json", "{}")
	write(t, from+"/notes.local", "abc")
	got, err := Ignored(src, from)
	if err != nil {
		t.Fatal(err)
	}
	var marked []string
	for _, f := range got {
		marked = append(marked, fmt.Sprintf("%s=%v", f.Path, f.Default))
	}
	if want := ".env=true,config/dev.json=true,notes.local=false"; strings.Join(marked, ",") != want {
		t.Fatalf("got  %s\nwant %s", strings.Join(marked, ","), want)
	}
}

func TestTheIgnoredListKeepsTheDefaultFilesWhenThereAreTooMany(t *testing.T) {
	src, from, _, _ := repos(t)
	write(t, from+"/.gitignore", "*.tmp\n")
	write(t, from+"/zzz.env", "late")
	write(t, from+"/.worktreeinclude", "zzz.env\n")
	for i := range MaxIgnored + 20 {
		write(t, from+fmt.Sprintf("/f%03d.tmp", i), "x")
	}
	got, err := Ignored(src, from)
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != MaxIgnored {
		t.Fatalf("%d files", len(got))
	}
	if got[len(got)-1].Path != "zzz.env" {
		t.Fatalf("the default file was cut: %s", got[len(got)-1].Path)
	}
	for i := 1; i < len(got); i++ {
		if got[i-1].Path >= got[i].Path {
			t.Fatalf("not sorted at %d: %s, %s", i, got[i-1].Path, got[i].Path)
		}
	}
}

func TestAProjectWithNothingIgnoredListsNothing(t *testing.T) {
	src, from, _, _ := repos(t)
	got, err := Ignored(src, from)
	if err != nil || len(got) != 0 {
		t.Fatal(got, err)
	}
}

func TestCopyingChosenFilesCopiesOnlyThoseAndNoneWhenTheListIsEmpty(t *testing.T) {
	src, from, dst, project := repos(t)
	write(t, from+"/.env", "KEY=1")
	write(t, from+"/notes.local", "abc")
	write(t, from+"/config/dev.json", "{}")
	copied, err := CopyChosen(src, from, dst, project, []string{"notes.local", "config/../config/dev.json", "../escape", ".git/config", "/etc/passwd", "notes.local"})
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(copied.Copied, ",") != "notes.local,config/dev.json" || len(copied.Skipped) != 3 {
		t.Fatalf("%+v", copied)
	}
	if _, err := os.Stat(project + "/.env"); err == nil {
		t.Fatal("copied a file that wasn't chosen")
	}
	none, err := CopyChosen(src, from, dst, t.TempDir(), []string{})
	if err != nil || len(none.Copied) != 0 || len(none.Skipped) != 0 {
		t.Fatal(none, err)
	}
}
