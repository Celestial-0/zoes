package botstore

import (
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestAStarterSoulOpensWithTheJobAsItsFirstParagraph(t *testing.T) {
	soul := string(StarterSoul("Watch our search rankings every morning\nand tell me what moved."))
	first, rest, ok := strings.Cut(soul, "\n\n")
	if !ok || first != "Watch our search rankings every morning and tell me what moved." {
		t.Fatalf("first paragraph = %q", first)
	}
	if !strings.HasPrefix(rest, "## How I work") || !strings.HasSuffix(soul, "\n") {
		t.Fatalf("soul = %q", soul)
	}
}

func TestAStarterSoulWithNoJobSaysTheFirstChatWritesIt(t *testing.T) {
	first, _, _ := strings.Cut(string(StarterSoul("  ")), "\n\n")
	if first != noJob {
		t.Fatalf("first paragraph = %q", first)
	}
}

func TestAnUpdateChangesOnlyWhatThePatchNames(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Project: "p1", Model: "sonnet", Tools: []string{"Read"}, Avatar: "fox", Access: "edits"})
	name, model, paused := "Ranger", "opus", true
	got, err := f.s.UpdateBot(b.ID, BotPatch{Name: &name, Model: &model, Paused: &paused})
	if err != nil {
		t.Fatal(err)
	}
	again, err := f.s.Bot(b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if again.Name != "Ranger" || again.Model != "opus" || !again.Paused || again.Project != "p1" || again.Avatar != "fox" ||
		again.Access != "edits" || !reflect.DeepEqual(again.Tools, []string{"Read"}) {
		t.Fatalf("bot = %+v", again)
	}
	if !reflect.DeepEqual(got, again) {
		t.Fatalf("UpdateBot gave %+v, the store holds %+v", got, again)
	}
}

func TestAnUpdateCanGiveEveryToolBackOrTakeThemAll(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Tools: []string{"Read"}})
	var all []string
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Tools: &all}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Tools != nil {
		t.Fatalf("tools = %#v, want nil (every tool)", again.Tools)
	}
	none := []string{}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Tools: &none}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Tools == nil || len(again.Tools) != 0 {
		t.Fatalf("tools = %#v, want an empty list (no tool)", again.Tools)
	}
}

func TestAnUpdateToNoProjectClearsTheProject(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Project: "p1"})
	none := ""
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Project: &none}); err != nil {
		t.Fatal(err)
	}
	if again, _ := f.s.Bot(b.ID); again.Project != "" {
		t.Fatalf("project = %q", again.Project)
	}
}

func TestRenamingABotToAnotherBotsNameIsRefusedButItsOwnNameInAnotherCaseIsNot(t *testing.T) {
	f := newStore(t)
	scout := f.bot(t, Bot{Name: "Scout"})
	f.bot(t, Bot{Name: "Ranger"})
	taken := "ranger"
	if _, err := f.s.UpdateBot(scout.ID, BotPatch{Name: &taken}); !errors.Is(err, ErrNameTaken) {
		t.Fatalf("err = %v, want ErrNameTaken", err)
	}
	own := "SCOUT"
	if got, err := f.s.UpdateBot(scout.ID, BotPatch{Name: &own}); err != nil || got.Name != "SCOUT" {
		t.Fatalf("got %+v, %v", got, err)
	}
}

func TestTwoNamesThatDifferOnlyInANonASCIICaseAreTheSameName(t *testing.T) {
	f := newStore(t)
	echo := f.bot(t, Bot{Name: "Écho"})
	if _, err := f.s.CreateBot(Bot{Name: "écho"}, []byte("soul"), nil, 2); !errors.Is(err, ErrNameTaken) {
		t.Fatalf("a second Écho: err = %v, want ErrNameTaken", err)
	}
	scout := f.bot(t, Bot{Name: "Scout"})
	taken := "éCHO"
	if _, err := f.s.UpdateBot(scout.ID, BotPatch{Name: &taken}); !errors.Is(err, ErrNameTaken) {
		t.Fatalf("a rename to Écho: err = %v, want ErrNameTaken", err)
	}
	own := "écho"
	if got, err := f.s.UpdateBot(echo.ID, BotPatch{Name: &own}); err != nil || got.Name != own {
		t.Fatalf("Écho renamed in its own case: %+v, %v", got, err)
	}
}

func TestAnUpdateWithABadAccessOrIdentityChangesNothing(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	name, access, identity, blank := "Ranger", "settings", "someone", " "
	for _, p := range []BotPatch{{Name: &name, Access: &access}, {Name: &name, GitHubIdentity: &identity}, {Name: &blank}} {
		if _, err := f.s.UpdateBot(b.ID, p); err == nil {
			t.Fatalf("patch %+v was taken", p)
		}
	}
	if again, _ := f.s.Bot(b.ID); again.Name != "Scout" || again.Access != "auto" || again.GitHubIdentity != "" {
		t.Fatalf("bot = %+v", again)
	}
}

func TestUpdatingABotThatIsGoneIsUnknown(t *testing.T) {
	f := newStore(t)
	name := "Ranger"
	if _, err := f.s.UpdateBot("bot_gone", BotPatch{Name: &name}); !errors.Is(err, ErrUnknown) {
		t.Fatalf("err = %v, want ErrUnknown", err)
	}
}

// A bot made with skills has them approved as made, so its first run loads them.
func TestABotMadeWithSkillsHasThemApprovedAsMade(t *testing.T) {
	f := newStore(t)
	b, err := f.s.CreateBot(Bot{Name: "Scout"}, StarterSoul(""), map[string][]byte{"seo/SKILL.md": []byte("x")}, 1)
	if err != nil {
		t.Fatal(err)
	}
	got, err := f.s.Skills(b.ID)
	if err != nil || len(got) != 1 || got[0] != (Skill{Name: "seo", Sha: SkillSHA([]byte("x")), Approved: true}) {
		t.Fatalf("skills = %+v, %v", got, err)
	}
}

// A switch of harness drops the model and effort it doesn't name, which named the old harness's; the workers' list
// is kept as given, and an empty one is the bot's own harness again.
func TestAHarnessSwitchDropsTheOldHarnesssModelAndKeepsTheWorkers(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Model: "opus", Effort: "max", Access: "edits"})
	if b.Harness() != "claude" || !reflect.DeepEqual(b.WorkerHarnesses(), []string{"claude"}) {
		t.Fatalf("a new bot runs on %q, its workers on %q", b.Harness(), b.WorkerHarnesses())
	}
	codex, workers := "codex", []string{"codex", "claude"}
	got, err := f.s.UpdateBot(b.ID, BotPatch{Agent: &codex, Workers: &workers})
	if err != nil {
		t.Fatal(err)
	}
	again, _ := f.s.Bot(b.ID)
	if again.Agent != "codex" || again.Model != "" || again.Effort != "" || !reflect.DeepEqual(again.Workers, workers) || !reflect.DeepEqual(got, again) {
		t.Fatalf("bot = %+v", again)
	}
	model, none := "gpt-5.5", []string{}
	if again, err = f.s.UpdateBot(b.ID, BotPatch{Model: &model, Workers: &none}); err != nil {
		t.Fatal(err)
	}
	if again.Model != "gpt-5.5" || !reflect.DeepEqual(again.WorkerHarnesses(), []string{"codex"}) {
		t.Fatalf("bot = %+v, workers %q", again, again.WorkerHarnesses())
	}
	claude := "claude"
	if again, err = f.s.UpdateBot(b.ID, BotPatch{Agent: &claude, Model: &model}); err != nil || again.Model != "gpt-5.5" {
		t.Fatalf("a switch that names its model keeps it: %+v, %v", again, err)
	}
}

func TestAJobIsTheSoulsFirstParagraphAndRewritingItKeepsTheInstructions(t *testing.T) {
	soul := "Watch our rankings\nevery morning.\n\n## How I work\n\nShort notes."
	if got := Job(soul); got != "Watch our rankings every morning." {
		t.Fatalf("job = %q", got)
	}
	if got := WithJob(soul, " Find pages\nthat fell. "); got != "Find pages that fell.\n\n## How I work\n\nShort notes." {
		t.Fatalf("soul = %q", got)
	}
	if Job(string(StarterSoul(""))) != "" {
		t.Fatal("the starter's placeholder reads as a job")
	}
	if got := WithJob("# Scout\n\nRules.", "Find pages."); got != "Find pages.\n\n# Scout\n\nRules." || Job("# Scout\n\nRules.") != "" {
		t.Fatalf("a soul opening with a heading = %q", got)
	}
}

func TestARewrittenJobKeepsWhatFollowsALineOfOnlySpaces(t *testing.T) {
	soul := "Watch rankings.\n  \nKeep a daily log."
	if got := Job(soul); got != "Watch rankings." {
		t.Fatalf("job = %q", got)
	}
	if got := WithJob(soul, "Find pages."); got != "Find pages.\n\nKeep a daily log." {
		t.Fatalf("soul = %q", got)
	}
}

func TestAPatchedJobRewritesOnlySoulsFirstParagraph(t *testing.T) {
	f := newStore(t)
	b, err := f.s.CreateBot(Bot{Name: "Scout"}, StarterSoul("Watch rankings."), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	job := "Find pages that fell."
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Job: &job}); err != nil {
		t.Fatal(err)
	}
	soul, _ := f.s.ReadBotFile(b.ID, "SOUL.md")
	if f.s.BotJob(b.ID) != job || !strings.Contains(soul.Content, "## How I work") {
		t.Fatalf("soul = %q", soul.Content)
	}
}

func TestAJobPatchThatCantReadTheSoulChangesNothingElse(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if err := os.Remove(filepath.Join(BotDir(f.state, b.ID), "SOUL.md")); err != nil {
		t.Fatal(err)
	}
	codex, job := "codex", "Find pages that fell."
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Agent: &codex, Job: &job}); err == nil {
		t.Fatal("a job patch with no SOUL.md to rewrite succeeded")
	}
	if again, _ := f.s.Bot(b.ID); again.Harness() != "claude" {
		t.Fatalf("the harness switched to %q though the patch failed", again.Harness())
	}
}

func TestABotWorksInManyProjectsAndTheFirstLeads(t *testing.T) {
	f := newStore(t)
	if _, err := f.db.Exec(`INSERT INTO projects (id, path, position) VALUES ('p3', '/r', 2)`); err != nil {
		t.Fatal(err)
	}
	b := f.bot(t, Bot{Name: "Scout", Projects: []string{"p2", "p1", "p3"}})
	if got, _ := f.s.Bot(b.ID); got.Project != "p2" || !reflect.DeepEqual(got.Projects, []string{"p2", "p1", "p3"}) {
		t.Fatalf("bot = %+v", got)
	}
	order := []string{"p3", "p2"}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Projects: &order}); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(b.ID); got.Project != "p3" || !reflect.DeepEqual(got.Projects, order) {
		t.Fatalf("after reordering, bot = %+v", got)
	}
	one := "p1"
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Project: &one}); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(b.ID); got.Project != "p1" || !reflect.DeepEqual(got.Projects, []string{"p1"}) {
		t.Fatalf("after setting one project, bot = %+v", got)
	}
	if _, err := f.db.Exec(`DELETE FROM projects WHERE id = 'p1'`); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(b.ID); got.Project != "" || got.Projects != nil {
		t.Fatalf("after its project went, bot = %+v", got)
	}
	twice := []string{"p2", "p2"}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Projects: &twice}); err == nil {
		t.Fatal("a project listed twice was taken")
	}
}

func TestPinningKeepsWhenAndUnpinningClearsIt(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	on, off := true, false
	got, err := f.s.UpdateBot(b.ID, BotPatch{Pinned: &on})
	if err != nil || got.PinnedAt == 0 {
		t.Fatalf("pinned = %+v, %v", got, err)
	}
	again, _ := f.s.UpdateBot(b.ID, BotPatch{Pinned: &on})
	if again.PinnedAt != got.PinnedAt {
		t.Fatal("pinning a pinned bot moved it in the strip")
	}
	if got, _ := f.s.UpdateBot(b.ID, BotPatch{Pinned: &off}); got.PinnedAt != 0 {
		t.Fatalf("unpinned = %+v", got)
	}
}

func TestNewWorkFoldersAndCommandsRoundTrip(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	if b.NewWork != NewWorkAsk {
		t.Fatalf("new work = %q, want ask by default", b.NewWork)
	}
	now, folders, allow := NewWorkNow, []string{"apps/web/**"}, []string{"pnpm vitest run apps/web", "git status*"}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{NewWork: &now, KeepTo: &folders, Allow: &allow}); err != nil {
		t.Fatal(err)
	}
	got, _ := f.s.Bot(b.ID)
	if got.NewWork != NewWorkNow || !reflect.DeepEqual(got.KeepTo, folders) || !reflect.DeepEqual(got.Allow, allow) {
		t.Fatalf("bot = %+v", got)
	}
	removed := []string{"git status*"}
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Allow: &removed}); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(b.ID); !reflect.DeepEqual(got.Allow, removed) {
		t.Fatalf("after Remove, allow = %v", got.Allow)
	}
	for _, p := range []BotPatch{{NewWork: ptr("later")}, {KeepTo: &[]string{"/etc/**"}}, {KeepTo: &[]string{"../x"}}, {Allow: &[]string{" "}}} {
		if _, err := f.s.UpdateBot(b.ID, p); err == nil {
			t.Fatalf("%+v was taken", p)
		}
	}
}

func TestANewAccessReachesTheBotsRunningHomeChatButNotItsWorkers(t *testing.T) {
	f := newStore(t)
	ask := "ask"
	b := f.bot(t, Bot{Name: "Scout", Access: ask})
	home, err := f.s.NewRun(RunSpec{BotID: b.ID, Kind: KindChat, Approver: Owner, Access: ask}, "sid-1", 5)
	if err != nil {
		t.Fatal(err)
	}
	worker, err := f.s.NewRun(RunSpec{Kind: KindWorker, Parent: home.ID, Access: ask}, "sid-2", 6)
	if err != nil {
		t.Fatal(err)
	}
	full := "full"
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Access: &full}); err != nil {
		t.Fatal(err)
	}
	if r, _ := f.s.Run(home.ID); r.EffectiveMode != "full" {
		t.Fatalf("home chat mode = %q, want full", r.EffectiveMode)
	}
	if r, _ := f.s.Run(worker.ID); r.EffectiveMode != "ask" {
		t.Fatalf("worker mode = %q, want ask", r.EffectiveMode)
	}
}
