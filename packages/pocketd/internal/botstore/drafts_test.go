package botstore

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"sync"
	"testing"
)

const day = int64(24 * 60 * 60 * 1000)

func seoDraft() BotDraft {
	return BotDraft{Name: "SEO", Soul: "You audit the site.",
		Skills: []SkillDraft{{Name: "audit-checklist", Body: "# Audit\n"}}, Connectors: []string{"Search Console"}}
}

// A proposed bot is an open draft for fourteen days, with the proposer's reason; nothing else exists until it is accepted.
func TestAProposedBotIsAnOpenDraftForFourteenDaysAndMakesNoBot(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Marketing lead"})
	d, err := f.s.ProposeBot(lead.ID, seoDraft(), "Search traffic needs an owner", 1000)
	if err != nil {
		t.Fatal(err)
	}
	if d.Kind != DraftBot || d.Status != DraftOpen || d.Proposer != lead.ID || d.Why != "Search traffic needs an owner" || d.ExpiresAt != 1000+14*day {
		t.Fatalf("draft = %+v", d)
	}
	ds, err := f.s.Drafts(2000)
	if err != nil || len(ds) != 1 || ds[0].ID != d.ID || ds[0].Status != DraftOpen || ds[0].Why != d.Why {
		t.Fatalf("drafts = %+v, %v", ds, err)
	}
	got, err := ds[0].Bot()
	if err != nil || got.Name != "SEO" || got.Skills[0].Name != "audit-checklist" || got.Connectors[0] != "Search Console" {
		t.Fatalf("body = %+v, %v", got, err)
	}
	if bs, _ := f.s.Bots(); len(bs) != 1 {
		t.Fatalf("bots = %v, want only the proposer", names(bs))
	}
}

// A bot draft is refused without a name or a soul, with a skill name that leaves its folder, or with two skills of one name.
func TestABotDraftNeedsANameASoulAndSkillNamesThatStayInTheirFolder(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	for name, d := range map[string]BotDraft{
		"no name":         {Soul: "x"},
		"no soul":         {Name: "SEO"},
		"skill escapes":   {Name: "SEO", Soul: "x", Skills: []SkillDraft{{Name: "../evil", Body: "x"}}},
		"skill twice":     {Name: "SEO", Soul: "x", Skills: []SkillDraft{{Name: "a", Body: "x"}, {Name: "a", Body: "y"}}},
		"empty connector": {Name: "SEO", Soul: "x", Connectors: []string{" "}},
	} {
		if _, err := f.s.ProposeBot(lead.ID, d, "why", 1); err == nil {
			t.Errorf("%s: proposed", name)
		}
	}
	if ds, _ := f.s.Drafts(1); len(ds) != 0 {
		t.Fatalf("drafts = %+v, want none", ds)
	}
}

// Propose is the one way in: a skill draft is stored as its proposer sent it (slice D checks skills), and a kind
// that is none of bot, group or skill is refused.
func TestProposeStoresASkillDraftAndRefusesAKindThatIsNone(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	d, err := f.s.Propose(lead.ID, DraftSkill, json.RawMessage(`{"name":"weekly-report","body":"List the pages that fell."}`), "asked twice", 1)
	if err != nil || d.Kind != DraftSkill || d.Why != "asked twice" || d.Proposer != lead.ID {
		t.Fatalf("skill draft = %+v, %v", d, err)
	}
	if _, err := f.s.Propose(lead.ID, "team", json.RawMessage(`{}`), "x", 1); err == nil {
		t.Fatal("a team draft was proposed")
	}
	if ds, _ := f.s.Drafts(2); len(ds) != 1 || string(ds[0].Body) != `{"name":"weekly-report","body":"List the pages that fell."}` {
		t.Fatalf("drafts = %+v", ds)
	}
}

// A folder where the skill's SKILL.md goes can't be replaced by the file, so the accept fails whole: the draft stays
// open and approves nothing, and once the folder is gone a retry makes the skill.
func TestASkillDraftWhoseFileIsBlockedByAFolderStaysOpen(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	d, err := f.s.Propose(lead.ID, DraftSkill, json.RawMessage(`{"name":"review","body":"Read the diff."}`), "why", 1)
	if err != nil {
		t.Fatal(err)
	}
	blocked := filepath.Join(SkillsDir(f.state, lead.ID), "review", "SKILL.md")
	if err := os.MkdirAll(blocked, 0o700); err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 2); err == nil {
		t.Fatal("the accept succeeded over a folder")
	}
	if ds, _ := f.s.Drafts(3); ds[0].Status != DraftOpen {
		t.Fatalf("draft = %+v, want open", ds[0])
	}
	if approved, _ := f.s.ApprovedSkills(lead.ID); len(approved) != 0 {
		t.Fatalf("approved = %+v", approved)
	}
	if err := os.Remove(blocked); err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 4); err != nil {
		t.Fatalf("retry: %v", err)
	}
}

// A dismissed draft is closed: dismissing it again is refused as gone.
func TestADismissedDraftIsClosedAndCannotBeDismissedAgain(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 1)
	if err := f.s.DismissDraft(d.ID, 2); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DismissDraft(d.ID, 3); !errors.Is(err, ErrDraftGone) {
		t.Fatalf("second dismiss = %v, want ErrDraftGone", err)
	}
	if err := f.s.DismissDraft("drf_unknown", 3); !errors.Is(err, ErrDraftGone) {
		t.Fatalf("unknown draft = %v, want ErrDraftGone", err)
	}
	if ds, _ := f.s.Drafts(4); ds[0].Status != DraftDismissed || ds[0].ClosedAt != 2 {
		t.Fatalf("draft = %+v, want dismissed at 2", ds[0])
	}
}

// An open draft is expired from its fourteenth day: it lists as expired, can't be dismissed, and ExpireDrafts writes
// that down once, telling subscribers only when something changed.
func TestAnOpenDraftExpiresAfterFourteenDays(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 0)
	heard := 0
	f.s.Subscribe(func() { heard++ })
	if n, err := f.s.ExpireDrafts(14*day - 1); err != nil || n != 0 || heard != 0 {
		t.Fatalf("a day early: expired %d, %v, heard %d", n, err, heard)
	}
	if ds, _ := f.s.Drafts(14 * day); ds[0].Status != DraftExpired {
		t.Fatalf("status on day 14 = %s, want expired", ds[0].Status)
	}
	if err := f.s.DismissDraft(d.ID, 14*day); !errors.Is(err, ErrDraftGone) {
		t.Fatalf("dismissing an expired draft = %v, want ErrDraftGone", err)
	}
	if n, err := f.s.ExpireDrafts(14 * day); err != nil || n != 1 || heard != 1 {
		t.Fatalf("on day 14: expired %d, %v, heard %d", n, err, heard)
	}
	if ds, _ := f.s.Drafts(29 * day); len(ds) != 0 {
		t.Fatalf("drafts after four weeks = %+v, want none listed", ds)
	}
}

func dirs(t *testing.T, path string) []string {
	t.Helper()
	es, err := os.ReadDir(path)
	if err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	var out []string
	for _, e := range es {
		out = append(out, e.Name())
	}
	return out
}

// Accepting a bot draft with the owner's edits makes that bot once: its folder with the soul, each skill written
// and approved by hash, first-run set; the draft is accepted and names it, and a second accept is refused.
func TestAcceptingABotDraftMakesTheBotWithItsApprovedSkillsOnce(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Marketing lead"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 1)
	edits := json.RawMessage(`{"bot":{"name":"SEO watcher","soul":"You audit the site.","skills":[{"name":"audit-checklist","body":"# Audit\n"}],"connectors":[]}}`)
	res, err := f.s.AcceptDraft(d.ID, edits, 2)
	if err != nil {
		t.Fatal(err)
	}
	if len(res.BotIDs) != 1 {
		t.Fatalf("result = %+v", res)
	}
	b, err := f.s.Bot(res.BotIDs[0])
	if err != nil || b.Name != "SEO watcher" || b.Project != "" || !b.FirstRun || b.Access != "auto" {
		t.Fatalf("bot = %+v, %v", b, err)
	}
	soul, _ := os.ReadFile(filepath.Join(BotDir(f.state, b.ID), "SOUL.md"))
	skill, _ := os.ReadFile(filepath.Join(SkillsDir(f.state, b.ID), "audit-checklist", "SKILL.md"))
	if string(soul) != "You audit the site." || string(skill) != "# Audit\n" {
		t.Fatalf("SOUL.md = %q, SKILL.md = %q", soul, skill)
	}
	var sha string
	if err := f.db.QueryRow(`SELECT sha256 FROM bot_skills WHERE bot_id = ? AND name = 'audit-checklist'`, b.ID).Scan(&sha); err != nil {
		t.Fatal(err)
	}
	if sum := sha256.Sum256(skill); sha != hex.EncodeToString(sum[:]) {
		t.Fatalf("approved hash %s isn't SKILL.md's", sha)
	}
	ds, _ := f.s.Drafts(3)
	if ds[0].Status != DraftAccepted || ds[0].Result.BotIDs[0] != b.ID || ds[0].ClosedAt != 2 {
		t.Fatalf("draft = %+v", ds[0])
	}
	if got, _ := ds[0].Bot(); got.Name != "SEO watcher" {
		t.Fatalf("accepted body = %+v, want the owner's edits", got)
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 3); !errors.Is(err, ErrDraftGone) {
		t.Fatalf("second accept = %v, want ErrDraftGone", err)
	}
	if bs, _ := f.s.Bots(); len(bs) != 2 {
		t.Fatalf("bots = %v, want the lead and SEO watcher", names(bs))
	}
}

// Edits of another kind than the draft are refused, and the draft stays open.
func TestEditsOfAnotherKindAreRefusedAndTheDraftStaysOpen(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "Lead"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 1)
	if _, err := f.s.AcceptDraft(d.ID, json.RawMessage(`{"skill":{"name":"seo","body":"x"}}`), 2); err == nil {
		t.Fatal("a bot draft was accepted with skill edits")
	}
	if ds, _ := f.s.Drafts(2); ds[0].Status != DraftOpen {
		t.Fatalf("status = %s, want open", ds[0].Status)
	}
}

// Two clients accepting one draft at once: one makes the bot, every other is refused as gone.
func TestTwoClientsAcceptingOneDraftAtOnceMakeEachBotOnce(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "PM"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 1)
	const clients = 8
	errs := make([]error, clients)
	var start, done sync.WaitGroup
	start.Add(1)
	for i := range clients {
		done.Add(1)
		go func() {
			defer done.Done()
			start.Wait()
			_, errs[i] = f.s.AcceptDraft(d.ID, nil, 2)
		}()
	}
	start.Done()
	done.Wait()
	won := 0
	for _, err := range errs {
		switch {
		case err == nil:
			won++
		case !errors.Is(err, ErrDraftGone):
			t.Fatalf("an accept failed with %v, want ErrDraftGone", err)
		}
	}
	bs, _ := f.s.Bots()
	if won != 1 || len(bs) != 2 || len(dirs(t, filepath.Join(f.state, "bots"))) != 2 {
		t.Fatalf("won %d, bots %v, folders %v", won, names(bs), dirs(t, filepath.Join(f.state, "bots")))
	}
}

// An accept that fails half way (the new bot's name was taken since) leaves no row and no folder, and the draft
// stays open, so the owner renames and accepts again.
func TestAFailedAcceptLeavesNothingAndTheDraftOpen(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "PM"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 1)
	f.bot(t, Bot{Name: "seo"}) // made by hand after the proposal
	before := dirs(t, filepath.Join(f.state, "bots"))
	if _, err := f.s.AcceptDraft(d.ID, nil, 2); !errors.Is(err, ErrNameTaken) {
		t.Fatalf("accept = %v, want ErrNameTaken", err)
	}
	if after := dirs(t, filepath.Join(f.state, "bots")); !slices.Equal(before, after) {
		t.Fatalf("bot folders %v after a failed accept, want %v", after, before)
	}
	var skills int
	f.db.QueryRow(`SELECT COUNT(*) FROM bot_skills`).Scan(&skills)
	if ds, _ := f.s.Drafts(2); ds[0].Status != DraftOpen || skills != 0 {
		t.Fatalf("draft = %s, skill rows %d; want open and none", ds[0].Status, skills)
	}
	b := seoDraft()
	b.Name += " 2"
	edits, _ := json.Marshal(map[string]BotDraft{"bot": b})
	if _, err := f.s.AcceptDraft(d.ID, edits, 3); err != nil {
		t.Fatalf("accept after renaming = %v", err)
	}
}

// A draft is refused from its fourteenth day.
func TestAnExpiredDraftCannotBeAccepted(t *testing.T) {
	f := newStore(t)
	lead := f.bot(t, Bot{Name: "PM"})
	d, _ := f.s.ProposeBot(lead.ID, seoDraft(), "why", 0)
	if _, err := f.s.AcceptDraft(d.ID, nil, 14*day); !errors.Is(err, ErrDraftGone) {
		t.Fatalf("accepting on day 14 = %v, want ErrDraftGone", err)
	}
}
