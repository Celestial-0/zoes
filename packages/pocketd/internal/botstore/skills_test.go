package botstore

import (
	"database/sql"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// writeSkillFile puts body at bot's skills/<name>/SKILL.md, as the owner or a bot editing the folder would.
func writeSkillFile(t *testing.T, f *fixture, bot, name, body string) {
	t.Helper()
	dir := filepath.Join(SkillsDir(f.state, bot), name)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "SKILL.md"), []byte(body), 0o600); err != nil {
		t.Fatal(err)
	}
}

func accept(t *testing.T, f *fixture, bot string, d SkillDraft) (string, error) {
	t.Helper()
	body, _ := json.Marshal(d)
	var name string
	err := f.s.change(func() error {
		var staged stagedFile
		if err := f.s.inTx(func(tx *sql.Tx) error {
			var err error
			name, staged, _, err = f.s.acceptSkill(tx, bot, body, 5)
			return err
		}); err != nil {
			return err
		}
		return staged.show()
	})
	return name, err
}

func TestAnAcceptedSkillDraftIsWrittenAndApprovedAsTheOwnerEditedIt(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	name, err := accept(t, f, b.ID, SkillDraft{Name: "seo-audit", Body: "Check titles first.", Why: "You asked: do it this way next time"})
	if err != nil || name != "seo-audit" {
		t.Fatalf("accept = %q, %v", name, err)
	}
	got, err := os.ReadFile(filepath.Join(SkillsDir(f.state, b.ID), "seo-audit", "SKILL.md"))
	if err != nil {
		t.Fatal(err)
	}
	want := "---\nname: seo-audit\ndescription: \"You asked: do it this way next time\"\n---\n\nCheck titles first."
	if string(got) != want {
		t.Fatalf("SKILL.md = %q, want %q", got, want)
	}
	if skills, err := f.s.Skills(b.ID); err != nil || !slices.Equal(skills, []Skill{{Name: "seo-audit", Sha: SkillSHA(got), Approved: true}}) {
		t.Fatalf("skills = %v, %v", skills, err)
	}
}

func TestASkillDraftWithItsOwnFrontMatterIsWrittenAsItIs(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	body := "---\nname: seo-audit\ndescription: Audit a page\n---\n\nSteps."
	if _, err := accept(t, f, b.ID, SkillDraft{Name: "seo-audit", Body: body, Why: "w"}); err != nil {
		t.Fatal(err)
	}
	if got, _ := os.ReadFile(filepath.Join(SkillsDir(f.state, b.ID), "seo-audit", "SKILL.md")); string(got) != body {
		t.Fatalf("SKILL.md = %q", got)
	}
}

func TestASkillDraftWithABadNameOrNoBodyIsRefusedAndWritesNothing(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	for _, d := range []SkillDraft{{Name: "../soul", Body: "x"}, {Name: "Big Name", Body: "x"}, {Name: "ok", Body: "  "}, {Name: "ok", Body: strings.Repeat("x", MaxSkillBody+1)}} {
		if _, err := accept(t, f, b.ID, d); err == nil {
			t.Errorf("%q accepted", d.Name)
		}
	}
	if entries, _ := os.ReadDir(SkillsDir(f.state, b.ID)); len(entries) != 0 {
		t.Fatalf("skills folder holds %v", entries)
	}
}

func TestASkillFileChangedAfterApprovalIsNoLongerApprovedNorHandedToARun(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if _, err := accept(t, f, b.ID, SkillDraft{Name: "seo-audit", Body: "v1", Why: "w"}); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.ApprovedSkills(b.ID); len(got) != 1 {
		t.Fatalf("approved = %v", got)
	}
	writeSkillFile(t, f, b.ID, "seo-audit", "v2, edited on disk")
	skills, _ := f.s.Skills(b.ID)
	if len(skills) != 1 || skills[0].Approved || skills[0].Sha != SkillSHA([]byte("v2, edited on disk")) {
		t.Fatalf("skills = %v", skills)
	}
	if got, _ := f.s.ApprovedSkills(b.ID); len(got) != 0 {
		t.Fatalf("approved after the edit = %v", got)
	}
}

func TestTheOwnerApprovesASkillOnlyAsTheySawIt(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	writeSkillFile(t, f, b.ID, "deploy", "Run make deploy.")
	if err := f.s.ApproveSkill(b.ID, "deploy", SkillSHA([]byte("an older text")), 3); !errors.Is(err, ErrSkillChanged) {
		t.Fatalf("approve with a stale sha = %v", err)
	}
	if err := f.s.ApproveSkill(b.ID, "deploy", SkillSHA([]byte("Run make deploy.")), 3); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.ApprovedSkills(b.ID); string(got["deploy"]) != "Run make deploy." {
		t.Fatalf("approved = %q", got)
	}
	for _, c := range []struct{ bot, name string }{{"bot_nobody", "deploy"}, {b.ID, "missing"}, {b.ID, "../x"}} {
		if err := f.s.ApproveSkill(c.bot, c.name, "sha", 3); !errors.Is(err, ErrUnknown) {
			t.Errorf("approve %s/%s = %v", c.bot, c.name, err)
		}
	}
}

func TestARejectedSkillGoesToTheTrashWithItsApproval(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if _, err := accept(t, f, b.ID, SkillDraft{Name: "seo-audit", Body: "v1", Why: "w"}); err != nil {
		t.Fatal(err)
	}
	if err := f.s.RejectSkill(b.ID, "seo-audit"); err != nil {
		t.Fatal(err)
	}
	if want := filepath.Join(SkillsDir(f.state, b.ID), "seo-audit"); !slices.Contains(f.trashed, want) {
		t.Fatalf("trashed %v, want %s", f.trashed, want)
	}
	var n int
	f.db.QueryRow(`SELECT COUNT(*) FROM bot_skills WHERE bot_id = ?`, b.ID).Scan(&n)
	if skills, _ := f.s.Skills(b.ID); len(skills) != 0 || n != 0 {
		t.Fatalf("skills = %v, rows = %d", skills, n)
	}
	if err := f.s.RejectSkill(b.ID, "seo-audit"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("second reject = %v", err)
	}
}

func TestADeletedBotTakesItsSkillApprovalsWithIt(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if _, err := accept(t, f, b.ID, SkillDraft{Name: "seo-audit", Body: "v1", Why: "w"}); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DeleteBot(b.ID); err != nil {
		t.Fatal(err)
	}
	var n int
	f.db.QueryRow(`SELECT COUNT(*) FROM bot_skills`).Scan(&n)
	if n != 0 {
		t.Fatalf("%d approvals outlive the bot", n)
	}
	if _, err := f.s.Skills(b.ID); !errors.Is(err, ErrUnknown) {
		t.Fatalf("skills of a deleted bot = %v", err)
	}
}

// Accepting a skill draft whose skills/<name> a run turned into a symlink is refused, and writes nothing through it:
// not outside the bot's folder, not into another bot's approved skill.
func TestAcceptingASkillDraftRefusesASkillFolderARunTurnedIntoASymlink(t *testing.T) {
	f := newStore(t)
	scout, ana := f.bot(t, Bot{Name: "Scout"}), f.bot(t, Bot{Name: "Ana"})
	d0, err := f.s.Propose(ana.ID, DraftSkill, []byte(`{"name":"deploy","body":"Ana's own deploy steps."}`), "why", 1)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.AcceptDraft(d0.ID, nil, 2); err != nil {
		t.Fatal(err)
	}
	outside := t.TempDir()
	for name, target := range map[string]string{"deploy": filepath.Join(SkillsDir(f.state, ana.ID), "deploy"), "notes": outside} {
		if err := os.Symlink(target, filepath.Join(SkillsDir(f.state, scout.ID), name)); err != nil {
			t.Fatal(err)
		}
		d, err := f.s.Propose(scout.ID, DraftSkill, []byte(`{"name":"`+name+`","body":"Scout wrote this."}`), "why", 3)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := f.s.AcceptDraft(d.ID, nil, 4); !errors.Is(err, ErrLinked) {
			t.Fatalf("accept of %s through a symlink = %v, want ErrLinked", name, err)
		}
	}
	if b, err := os.ReadFile(filepath.Join(outside, "SKILL.md")); err == nil {
		t.Fatalf("accepting Scout's skill wrote outside Scout's folder: %q", b)
	}
	if got, _ := f.s.ApprovedSkills(ana.ID); !strings.Contains(string(got["deploy"]), "Ana's own deploy steps.") {
		t.Fatalf("Ana's approved deploy skill = %q", got["deploy"])
	}
	if got, _ := f.s.ApprovedSkills(scout.ID); len(got) != 0 {
		t.Fatalf("Scout's approved skills = %v, want none", got)
	}
}
