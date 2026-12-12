package botstore

import (
	"os"
	"path/filepath"
	"testing"
)

// A bot's folder gets its soul, an empty memory and its skills once; a second seeding keeps what it holds.
func TestABotFolderIsSeededOnceAndKeepsWhatItHolds(t *testing.T) {
	state := t.TempDir()
	if err := seedBot(state, "bot_a", []byte("I plan."), map[string][]byte{"spec/SKILL.md": []byte("# Spec")}); err != nil {
		t.Fatal(err)
	}
	if err := seedBot(state, "bot_a", []byte("I was replaced."), nil); err != nil {
		t.Fatal(err)
	}
	dir := BotDir(state, "bot_a")
	if dir != filepath.Join(state, "bots", "bot_a") || SkillsDir(state, "bot_a") != filepath.Join(dir, "skills") {
		t.Fatal(dir)
	}
	for name, want := range map[string]string{"SOUL.md": "I plan.", "MEMORY.md": "", "skills/spec/SKILL.md": "# Spec"} {
		if got, err := os.ReadFile(filepath.Join(dir, name)); err != nil || string(got) != want {
			t.Errorf("%s: %q %v", name, got, err)
		}
	}
	if st, err := os.Stat(filepath.Join(dir, "memory")); err != nil || !st.IsDir() {
		t.Fatal("no memory folder")
	}
}

// A skill path that climbs out of skills/ is refused before anything is written.
func TestASkillThatLeavesTheSkillsFolderIsRefused(t *testing.T) {
	state := t.TempDir()
	if err := seedBot(state, "bot_a", nil, map[string][]byte{"../SOUL.md": []byte("x")}); err == nil {
		t.Fatal("wrote outside skills/")
	}
	if _, err := os.Stat(BotDir(state, "bot_a")); !os.IsNotExist(err) {
		t.Fatal("made a folder for a refused bot")
	}
}

// A group's folder is under state and its NOTES.md, once written, is kept.
func TestAGroupFolderKeepsItsNotes(t *testing.T) {
	state := t.TempDir()
	g := Group{Folder: "teams/team-a"}
	if err := seedGroup(state, g, []byte("# Notes\n")); err != nil {
		t.Fatal(err)
	}
	os.WriteFile(filepath.Join(GroupDir(state, g), "NOTES.md"), []byte("Prefers Go."), 0o600)
	if err := seedGroup(state, g, []byte("# Notes\n")); err != nil {
		t.Fatal(err)
	}
	if got, _ := os.ReadFile(filepath.Join(state, "teams", "team-a", "NOTES.md")); string(got) != "Prefers Go." {
		t.Fatalf("%q", got)
	}
}
