package bots

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestExtractWritesThePluginWithTheGuardInItsHooks(t *testing.T) {
	dir, err := Extract(t.TempDir(), "'/bin/pocketd' guard '/s/teams'")
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range []string{".claude-plugin/plugin.json"} {
		if _, err := os.Stat(filepath.Join(dir, p)); err != nil {
			t.Error(err)
		}
	}
	raw, err := os.ReadFile(filepath.Join(dir, hooksFile))
	if err != nil {
		t.Fatal(err)
	}
	var hooks struct {
		Hooks map[string][]struct {
			Matcher string
			Hooks   []struct{ Type, Command string }
		}
	}
	if err := json.Unmarshal(raw, &hooks); err != nil {
		t.Fatal(err)
	}
	pre := hooks.Hooks["PreToolUse"]
	if len(pre) != 1 || pre[0].Matcher != guarded || len(pre[0].Hooks) != 1 || pre[0].Hooks[0].Command != "'/bin/pocketd' guard '/s/teams'" {
		t.Fatalf("%s", raw)
	}
}

func TestExtractingTheSameContentAgainWritesNothing(t *testing.T) {
	root := t.TempDir()
	dir, err := Extract(root, "guard")
	if err != nil {
		t.Fatal(err)
	}
	manifest := filepath.Join(dir, ".claude-plugin", "plugin.json")
	old := time.Now().Add(-time.Hour).Truncate(time.Second)
	if err := os.Chtimes(manifest, old, old); err != nil {
		t.Fatal(err)
	}
	again, err := Extract(root, "guard")
	if err != nil || again != dir {
		t.Fatalf("%q %v", again, err)
	}
	if st, _ := os.Stat(manifest); !st.ModTime().Equal(old) {
		t.Fatalf("plugin.json was written again at %v", st.ModTime())
	}
	other, err := Extract(root, "another guard")
	if err != nil || other == dir {
		t.Fatalf("a different hook shares the folder: %q %v", other, err)
	}
	if entries, _ := os.ReadDir(root); len(entries) != 2 {
		t.Fatalf("%v", entries)
	}
}
