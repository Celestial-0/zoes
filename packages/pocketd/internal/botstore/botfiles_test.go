package botstore

import (
	"errors"
	"os"
	"path/filepath"
	"testing"
)

func TestAClientReadsASoulWithItsRevisionAndAMissingMemoryFileAsEmpty(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	got, err := f.s.ReadBotFile(b.ID, "SOUL.md")
	if want := (BotFile{Path: "SOUL.md", Content: "soul of Scout", Revision: Revision([]byte("soul of Scout"))}); err != nil || got != want {
		t.Fatalf("got %+v, %v; want %+v", got, err, want)
	}
	if got, err := f.s.ReadBotFile(b.ID, "memory/people.md"); err != nil || got != (BotFile{Path: "memory/people.md"}) {
		t.Fatalf("a missing file = %+v, %v", got, err)
	}
	empty, err := f.s.ReadBotFile(b.ID, "MEMORY.md")
	if err != nil || empty.Content != "" || empty.Revision != Revision(nil) {
		t.Fatalf("an empty MEMORY.md = %+v, %v", empty, err)
	}
}

func TestAWriteOnTheRevisionItReadReplacesTheFile(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	read, err := f.s.ReadBotFile(b.ID, "SOUL.md")
	if err != nil {
		t.Fatal(err)
	}
	got, err := f.s.WriteBotFile(b.ID, "SOUL.md", "I watch rankings.", read.Revision)
	if err != nil || got != (BotFile{Path: "SOUL.md", Content: "I watch rankings.", Revision: Revision([]byte("I watch rankings."))}) {
		t.Fatalf("got %+v, %v", got, err)
	}
	path := filepath.Join(BotDir(f.state, b.ID), "SOUL.md")
	if body, _ := os.ReadFile(path); string(body) != "I watch rankings." {
		t.Fatalf("SOUL.md = %q", body)
	}
	if info, _ := os.Stat(path); info.Mode().Perm() != 0o600 {
		t.Fatalf("mode = %v", info.Mode())
	}
	if left, _ := filepath.Glob(filepath.Join(BotDir(f.state, b.ID), "*.tmp-*")); len(left) != 0 {
		t.Fatalf("left behind %v", left)
	}
}

func TestAWriteOnAnOldRevisionIsStaleAndGivesTheFileAsItIsNow(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	read, _ := f.s.ReadBotFile(b.ID, "SOUL.md")
	path := filepath.Join(BotDir(f.state, b.ID), "SOUL.md")
	if err := os.WriteFile(path, []byte("the bot rewrote me"), 0o600); err != nil {
		t.Fatal(err)
	}
	now, err := f.s.WriteBotFile(b.ID, "SOUL.md", "mine", read.Revision)
	if !errors.Is(err, ErrStaleFile) || now.Content != "the bot rewrote me" || now.Revision != Revision([]byte("the bot rewrote me")) {
		t.Fatalf("got %+v, %v", now, err)
	}
	if body, _ := os.ReadFile(path); string(body) != "the bot rewrote me" {
		t.Fatalf("a stale write changed SOUL.md to %q", body)
	}
}

func TestCreatingAFileNeedsAnEmptyBaseAndAFileMadeMeanwhileIsStale(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if _, err := f.s.WriteBotFile(b.ID, "memory/clients/acme.md", "Acme likes short reports.", ""); err != nil {
		t.Fatal(err)
	}
	if body, _ := os.ReadFile(filepath.Join(BotDir(f.state, b.ID), "memory", "clients", "acme.md")); string(body) != "Acme likes short reports." {
		t.Fatalf("acme.md = %q", body)
	}
	if _, err := f.s.WriteBotFile(b.ID, "memory/clients/acme.md", "again", ""); !errors.Is(err, ErrStaleFile) {
		t.Fatalf("err = %v, want ErrStaleFile", err)
	}
}

func TestAClientCannotReachOutsideTheFilesItMayOpen(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	for _, p := range []string{"", ".", "../x.md", "/etc/passwd", "skills/../../x.md", "NOTES.md", "memory/../../x.md", `..\x.md`} {
		if _, err := f.s.ReadBotFile(b.ID, p); !errors.Is(err, ErrBadPath) {
			t.Errorf("read %q: err = %v, want ErrBadPath", p, err)
		}
	}
	for _, p := range []string{"skills/seo/SKILL.md", "memory/notes.txt", "NOTES.md"} {
		if _, err := f.s.WriteBotFile(b.ID, p, "x", ""); !errors.Is(err, ErrBadPath) {
			t.Errorf("write %q: err = %v, want ErrBadPath", p, err)
		}
	}
	if _, err := f.s.ReadBotFile(b.ID, "skills/seo/SKILL.md"); err != nil {
		t.Fatalf("a skill reads: %v", err)
	}
	outside := filepath.Join(t.TempDir(), "secret.md")
	if err := os.WriteFile(outside, []byte("secret"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(outside, filepath.Join(BotDir(f.state, b.ID), "memory", "out.md")); err != nil {
		t.Fatal(err)
	}
	if got, err := f.s.ReadBotFile(b.ID, "memory/out.md"); err == nil {
		t.Fatalf("a symlink out of the folder read as %+v", got)
	}
}

func TestAFileOfABotThatIsGoneIsUnknown(t *testing.T) {
	f := newStore(t)
	if _, err := f.s.ReadBotFile("bot_gone", "SOUL.md"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("read: %v", err)
	}
	if _, err := f.s.WriteBotFile("bot_gone", "SOUL.md", "x", ""); !errors.Is(err, ErrUnknown) {
		t.Fatalf("write: %v", err)
	}
}

// A bot.file write refuses a path under a symlink a run left in the bot's folder, even one pointing inside it:
// memory/ linked to skills/deploy would otherwise let a write replace an approved skill.
func TestWritingABotFileRefusesAPathUnderASymlink(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	dir := BotDir(f.state, b.ID)
	if err := os.MkdirAll(filepath.Join(dir, "skills", "deploy"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.RemoveAll(filepath.Join(dir, "memory")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("skills/deploy", filepath.Join(dir, "memory")); err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.WriteBotFile(b.ID, "memory/SKILL.md", "replaced", ""); !errors.Is(err, ErrLinked) {
		t.Fatalf("write under a symlink = %v, want ErrLinked", err)
	}
	if _, err := os.Stat(filepath.Join(dir, "skills", "deploy", "SKILL.md")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("the write landed in skills/deploy: %v", err)
	}
}
