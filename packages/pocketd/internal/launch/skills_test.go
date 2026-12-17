package launch

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/providers"
)

func putSkill(t *testing.T, st, bot, name, body string) {
	t.Helper()
	dir := filepath.Join(botstore.SkillsDir(st, bot), name)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "SKILL.md"), []byte(body), 0o600); err != nil {
		t.Fatal(err)
	}
}

func TestARunIsGivenOnlyTheSkillsTheOwnerApprovedAsTheyStand(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Scout", Access: "full"})
	putSkill(t, b.State, r.ID, "seo-audit", "v1")
	putSkill(t, b.State, r.ID, "unapproved", "nobody approved this")
	if err := s.ApproveSkill(r.ID, "seo-audit", botstore.SkillSHA([]byte("v1")), 2); err != nil {
		t.Fatal(err)
	}

	argv, run := launched(t, b, s, &bots.Bot{ID: r.ID}, "full")
	own := filepath.Join(b.State, "bot-runs", run.ID, "plugin")
	if got := strings.Join(argv, " "); !strings.Contains(got, "--plugin-dir /s/bots/zoes-1") || !strings.Contains(got, "--plugin-dir "+own) {
		t.Fatalf("argv %q lacks the shared plugin or %s", got, own)
	}
	if got, err := os.ReadFile(filepath.Join(own, "skills", "seo-audit", "SKILL.md")); err != nil || string(got) != "v1" {
		t.Fatalf("seo-audit = %q, %v", got, err)
	}
	if _, err := os.Stat(filepath.Join(own, "skills", "unapproved")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("an unapproved skill reached the run: %v", err)
	}
	if _, err := os.Stat(filepath.Join(own, ".claude-plugin", "plugin.json")); err != nil {
		t.Fatalf("no plugin.json: %v", err)
	}

	// Changed on disk after approval: the next launch is given no skill at all.
	putSkill(t, b.State, r.ID, "seo-audit", "v2, changed by something else")
	argv, run = launched(t, b, s, &bots.Bot{ID: r.ID}, "full")
	if n := strings.Count(strings.Join(argv, " "), "--plugin-dir "); n != 1 {
		t.Fatalf("argv %q has %d plugin dirs, want the shared one only", argv, n)
	}
	if _, err := os.Stat(filepath.Join(b.State, "bot-runs", run.ID, "plugin")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("the run has a plugin folder: %v", err)
	}
}

func TestAResumeRebuildsTheRunsSkillsFromWhatIsApprovedNow(t *testing.T) {
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "Scout", Access: "full"})
	putSkill(t, b.State, r.ID, "seo-audit", "v1")
	if err := s.ApproveSkill(r.ID, "seo-audit", botstore.SkillSHA([]byte("v1")), 2); err != nil {
		t.Fatal(err)
	}
	bot := &bots.Bot{ID: r.ID}
	_, run := launched(t, b, s, bot, "full")
	own := filepath.Join(b.State, "bot-runs", run.ID, "plugin")

	if err := s.RejectSkill(r.ID, "seo-audit"); err != nil {
		t.Fatal(err)
	}
	argv, f := b.flags(providers.Claude.ID, *bot, true)
	if f != nil {
		t.Fatal(f)
	}
	if strings.Contains(strings.Join(argv, " "), own) {
		t.Fatalf("a resume after the reject still names %s: %q", own, argv)
	}
	if _, err := os.Stat(own); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("the rejected skill's copy outlives the resume: %v", err)
	}
}
