package botstore

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"
)

// crew is a saved template: five members, the PM first.
func crew() Template {
	m := func(key, name string) TemplateMember {
		return TemplateMember{Key: key, Name: name, Access: "full", Soul: []byte("I am the " + key + ".")}
	}
	pm, tl := m("pm", "PM"), m("tech-lead", "Tech Lead")
	pm.Skills = map[string][]byte{"triage/SKILL.md": []byte("# Triage")}
	tl.Model, tl.Tools = "opus", []string{"Read", "Bash"}
	return Template{ID: "tpl_abcdefghijklmnop", Name: "Crew", Identity: "app",
		Members: []TemplateMember{pm, tl, m("designer", "Designer"), m("qa", "QA"), m("devops", "DevOps")}}
}

func keys(bs []Bot) []string {
	var out []string
	for _, b := range bs {
		out = append(out, b.TemplateKey)
	}
	return out
}

// A group from a template has one bot per member, in order, and every folder seeded.
func TestAGroupFromATemplateHasOneBotPerMember(t *testing.T) {
	f := newStore(t)
	g, made, err := f.s.CreateFromTemplate(crew(), "team-a", "p1", 7)
	if err != nil {
		t.Fatal(err)
	}
	if g.Folder != "groups/team-a" || g.Template != "tpl_abcdefghijklmnop" || g.Name != "Crew" || g.GitHubIdentity != "app" {
		t.Fatalf("%+v", g)
	}
	ms, _ := f.s.Members("team-a")
	if !reflect.DeepEqual(ms, made) || !reflect.DeepEqual(keys(ms), []string{"pm", "tech-lead", "designer", "qa", "devops"}) {
		t.Fatalf("%+v", ms)
	}
	if tl := ms[1]; tl.Name != "Tech Lead" || tl.Model != "opus" || !reflect.DeepEqual(tl.Tools, []string{"Read", "Bash"}) ||
		tl.Access != "full" || tl.Project != "p1" || !tl.FirstRun || tl.Template != "tpl_abcdefghijklmnop" {
		t.Fatalf("%+v", tl)
	}
	for _, b := range ms {
		if soul, _ := os.ReadFile(filepath.Join(BotDir(f.state, b.ID), "SOUL.md")); string(soul) != "I am the "+b.TemplateKey+"." {
			t.Errorf("%s: %q", b.TemplateKey, soul)
		}
	}
	if _, err := os.Stat(filepath.Join(SkillsDir(f.state, made[0].ID), "triage", "SKILL.md")); err != nil {
		t.Fatal(err)
	}
	if notes, _ := os.ReadFile(filepath.Join(f.state, "groups", "team-a", "NOTES.md")); string(notes) != groupNotes {
		t.Fatalf("%q", notes)
	}
}

// A second group from the template names its bots after the first's.
func TestASecondGroupFromTheTemplateNamesItsBotsAfterTheFirst(t *testing.T) {
	f := newStore(t)
	f.s.CreateFromTemplate(crew(), "team-a", "p1", 7)
	_, made, err := f.s.CreateFromTemplate(crew(), "", "p2", 8)
	if err != nil {
		t.Fatal(err)
	}
	if got := names(made); !reflect.DeepEqual(got, []string{"PM 2", "Tech Lead 2", "Designer 2", "QA 2", "DevOps 2"}) {
		t.Fatal(got)
	}
}

// Saving a group as a template keeps each member's soul, approved skills, settings and connector names, and none of
// its memory, notes, unapproved skills or connector configs.
func TestAGroupSavedAsATemplateKeepsSoulsAndApprovedSkillsButNoMemoryOrNotes(t *testing.T) {
	f := newStore(t)
	seo := f.bot(t, Bot{Name: "SEO watcher", Model: "sonnet", Effort: "high", Access: "edits", Tools: []string{"Read", "WebFetch"}})
	content := f.bot(t, Bot{Name: "Content", Access: "ask"})
	g := f.group(t, Group{Name: "Marketing", GitHubIdentity: IdentityOwner}, seo, content)
	write := func(path, body string) {
		t.Helper()
		if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	dir := BotDir(f.state, seo.ID)
	write(filepath.Join(dir, "MEMORY.md"), "The site is example.com.")
	write(filepath.Join(dir, "memory", "rankings.md"), "rank 3")
	write(filepath.Join(dir, "skills", "audit", "SKILL.md"), "Check titles.")
	write(filepath.Join(dir, "skills", "later", "SKILL.md"), "Never approved.")
	write(filepath.Join(GroupDir(f.state, g), "NOTES.md"), "Site: example.com")
	if err := f.s.ApproveSkill(seo.ID, "audit", SkillSHA([]byte("Check titles.")), 3); err != nil {
		t.Fatal(err)
	}
	if _, err := f.db.Exec(`INSERT INTO bot_connectors (bot_id, name, config, position) VALUES (?, 'search-console', '{"env":{"TOKEN":"s3cret"}}', 0)`, seo.ID); err != nil {
		t.Fatal(err)
	}

	tpl, ids, err := f.s.TemplateOf(g.ID)
	if err != nil {
		t.Fatal(err)
	}
	if tpl.ID != "" || tpl.Name != "Marketing" || tpl.Identity != IdentityOwner {
		t.Fatalf("id %q name %q identity %q", tpl.ID, tpl.Name, tpl.Identity)
	}
	if !slices.Equal(ids, []string{seo.ID, content.ID}) || len(tpl.Members) != 2 {
		t.Fatalf("ids %v, members %+v", ids, tpl.Members)
	}
	s, c := tpl.Members[0], tpl.Members[1]
	if s.Key != "seo-watcher" || s.Name != "SEO watcher" || s.Model != "sonnet" || s.Effort != "high" || s.Access != "edits" ||
		!slices.Equal(s.Tools, []string{"Read", "WebFetch"}) || string(s.Soul) != "soul of SEO watcher" {
		t.Fatalf("seo = %+v", s)
	}
	if !reflect.DeepEqual(s.Skills, map[string][]byte{"audit/SKILL.md": []byte("Check titles.")}) {
		t.Fatalf("skills = %q, want only the approved audit", s.Skills)
	}
	if !slices.Equal(s.Connectors, []string{"search-console"}) || len(s.Automations) != 0 {
		t.Fatalf("connectors %v automations %v", s.Connectors, s.Automations)
	}
	if c.Key != "content" || c.Access != "ask" || c.Tools != nil || len(c.Skills) != 0 || len(c.Connectors) != 0 {
		t.Fatalf("content = %+v", c)
	}
	for _, m := range tpl.Members {
		for _, leak := range []string{"example.com", "rank 3", "Never approved", "s3cret"} {
			if bytes.Contains(m.Soul, []byte(leak)) || slices.Contains(m.Connectors, leak) {
				t.Errorf("%s carries %q", m.Key, leak)
			}
			for path, body := range m.Skills {
				if strings.Contains(path, "later") || bytes.Contains(body, []byte(leak)) {
					t.Errorf("%s's skill %s carries %q", m.Key, path, leak)
				}
			}
		}
	}
}

// A group made from a template saves under its members' own keys.
func TestAGroupFromATemplateSavesUnderItsOwnMemberKeys(t *testing.T) {
	f := newStore(t)
	g, _, err := f.s.CreateFromTemplate(crew(), "", "p1", 7)
	if err != nil {
		t.Fatal(err)
	}
	tpl, _, err := f.s.TemplateOf(g.ID)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, m := range tpl.Members {
		got = append(got, m.Key)
	}
	if !slices.Equal(got, []string{"pm", "tech-lead", "designer", "qa", "devops"}) || tpl.Identity != "app" {
		t.Fatalf("keys %v identity %q", got, tpl.Identity)
	}
}

// A hand-made bot's key is its name made a key, counted up when another member has it; a name with no letters
// or digits it can use becomes "bot".
func TestAMemberKeyIsTheBotsNameMadeAKeyAndCountsUp(t *testing.T) {
	var taken []string
	for _, c := range []struct{ name, key, want string }{
		{"SEO watcher", "", "seo-watcher"},
		{"SEO  Watcher!", "", "seo-watcher-2"},
		{"QA", "qa", "qa"},
		{"QA 2", "qa", "qa-2"},
		{"日本", "", "bot"},
		{"An extremely long bot name that goes on and on", "", "an-extremely-long-bot-name-t"},
	} {
		got := memberKey(Bot{Name: c.name, TemplateKey: c.key}, taken)
		if got != c.want {
			t.Errorf("memberKey(%q, %q) = %q, want %q", c.name, c.key, got, c.want)
		}
		taken = append(taken, got)
	}
}

// An unknown group, a group of no bots and a bot with an empty soul save nothing.
func TestOnlyAGroupWhoseBotsAllHaveASoulSavesAsATemplate(t *testing.T) {
	f := newStore(t)
	if _, _, err := f.s.TemplateOf("grp_nope"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("unknown group: %v", err)
	}
	empty := f.group(t, Group{Name: "Empty"})
	if _, _, err := f.s.TemplateOf(empty.ID); err == nil {
		t.Fatal("saved a group of no bots")
	}
	a, b := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"})
	g := f.group(t, Group{Name: "Pair"}, a, b)
	if err := os.WriteFile(filepath.Join(BotDir(f.state, b.ID), "SOUL.md"), []byte("  \n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, _, err := f.s.TemplateOf(g.ID); err == nil {
		t.Fatal("saved a bot with an empty soul")
	}
}

// A saved template gets its folder and a row; deleting it trashes the folder and drops the row. A built-in has no
// row, so it can't be deleted.
func TestASavedTemplateIsIndexedAndDeletingItTrashesItsFolder(t *testing.T) {
	f := newStore(t)
	id, err := f.s.SaveTemplate("  SEO desk ", 5, func(dir string) error {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return err
		}
		return os.WriteFile(filepath.Join(dir, "template.json"), []byte("{}"), 0o600)
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(id, "tpl_") || len(id) != len("tpl_")+16 {
		t.Fatalf("id = %q", id)
	}
	rows, err := f.s.UserTemplates()
	if err != nil || !reflect.DeepEqual(rows, []TemplateRow{{ID: id, Name: "SEO desk", Path: "templates/" + id, CreatedAt: 5}}) {
		t.Fatalf("rows = %+v, %v", rows, err)
	}
	dir := filepath.Join(f.state, "templates", id)
	if got, err := f.s.TemplateDir(id); err != nil || got != dir {
		t.Fatalf("dir = %q, %v", got, err)
	}
	if err := f.s.DeleteTemplate(id); err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(f.trashed, []string{dir}) {
		t.Fatalf("trashed %v", f.trashed)
	}
	if rows, _ := f.s.UserTemplates(); len(rows) != 0 {
		t.Fatalf("rows after delete = %+v", rows)
	}
	for _, gone := range []string{id, "tpl_qrstuvwxyz234567"} {
		if _, err := f.s.TemplateDir(gone); !errors.Is(err, ErrUnknown) {
			t.Errorf("TemplateDir(%q) = %v", gone, err)
		}
		if err := f.s.DeleteTemplate(gone); !errors.Is(err, ErrUnknown) {
			t.Errorf("DeleteTemplate(%q) = %v", gone, err)
		}
	}
}

// A template with no name, or whose folder fails to write, leaves no row.
func TestATemplateThatCantBeWrittenLeavesNoRow(t *testing.T) {
	f := newStore(t)
	if _, err := f.s.SaveTemplate(" ", 5, func(string) error { return nil }); err == nil {
		t.Fatal("saved a template with no name")
	}
	if _, err := f.s.SaveTemplate("Kit", 5, func(string) error { return errors.New("disk full") }); err == nil {
		t.Fatal("a failed write saved")
	}
	if rows, _ := f.s.UserTemplates(); len(rows) != 0 {
		t.Fatalf("rows = %+v", rows)
	}
}

// Leaving the Designer out of a template makes the other four; the template itself is untouched.
func TestAGroupFromATemplateLeavesOutTheMembersTheOwnerOmits(t *testing.T) {
	f := newStore(t)
	house := crew()
	tpl, err := house.Without([]string{"designer"})
	if err != nil {
		t.Fatal(err)
	}
	g, made, err := f.s.CreateFromTemplate(tpl, "", "p1", 7)
	if err != nil {
		t.Fatal(err)
	}
	if got := keys(made); !slices.Equal(got, []string{"pm", "tech-lead", "qa", "devops"}) || g.Template != house.ID {
		t.Fatalf("keys %v template %q", got, g.Template)
	}
	if len(house.Members) != 5 {
		t.Fatalf("Without changed the template: %d members", len(house.Members))
	}
}

// A key the template has no member for, and every member at once, can't be left out.
func TestLeavingOutAnUnknownMemberOrEveryoneIsRefused(t *testing.T) {
	for _, omit := range [][]string{{"boss"}, {"tech-lead", "designer", "qa", "devops", "pm"}} {
		if _, err := crew().Without(omit); err == nil {
			t.Errorf("Without(%v) was allowed", omit)
		}
	}
}

// Leaving out the PM makes a group of the other members.
func TestLeavingOutThePMMakesAGroupOfTheOthers(t *testing.T) {
	f := newStore(t)
	tpl, err := crew().Without([]string{"pm"})
	if err != nil {
		t.Fatal(err)
	}
	_, made, err := f.s.CreateFromTemplate(tpl, "", "p1", 7)
	if err != nil {
		t.Fatal(err)
	}
	if got := keys(made); !slices.Equal(got, []string{"tech-lead", "designer", "qa", "devops"}) {
		t.Fatalf("keys %v", got)
	}
}

// A template member's skills are approved as its bot is made: the owner chose them by choosing the template.
func TestATemplateMembersSkillsAreApprovedAsItsBotIsMade(t *testing.T) {
	f := newStore(t)
	_, made, err := f.s.CreateFromTemplate(crew(), "", "p1", 7)
	if err != nil {
		t.Fatal(err)
	}
	skills, err := f.s.Skills(made[0].ID)
	if err != nil {
		t.Fatal(err)
	}
	if want := []Skill{{Name: "triage", Sha: SkillSHA([]byte("# Triage")), Approved: true}}; !reflect.DeepEqual(skills, want) {
		t.Fatalf("skills = %+v, want %+v", skills, want)
	}
}

// Saving a group as a template never follows a symlink a run left in a member's folder: a linked SOUL.md refuses the
// save, and a linked approved skill is left out.
func TestSavingATemplateFollowsNoSymlinkInABotsFolder(t *testing.T) {
	f := newStore(t)
	a, b := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"})
	g := f.group(t, Group{Name: "Pair"}, a, b)
	secret := filepath.Join(f.state, "secrets.json")
	if err := os.WriteFile(secret, []byte(`{"k":"sk-test-123"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	d, err := f.s.Propose(a.ID, DraftSkill, []byte(`{"name":"audit","body":"Check titles."}`), "why", 1)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 2); err != nil {
		t.Fatal(err)
	}
	// the run moves the approved skill aside and links its folder to a copy holding the same bytes
	skill := filepath.Join(SkillsDir(f.state, a.ID), "audit")
	if err := os.Rename(skill, skill+"-real"); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("audit-real", skill); err != nil {
		t.Fatal(err)
	}
	tpl, _, err := f.s.TemplateOf(g.ID)
	if err != nil {
		t.Fatal(err)
	}
	if len(tpl.Members[0].Skills) != 0 {
		t.Fatalf("a linked skill went into the template: %v", tpl.Members[0].Skills)
	}
	soul := filepath.Join(BotDir(f.state, b.ID), "SOUL.md")
	if err := os.Remove(soul); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("../../secrets.json", soul); err != nil {
		t.Fatal(err)
	}
	if tpl, _, err := f.s.TemplateOf(g.ID); !errors.Is(err, ErrLinked) {
		t.Fatalf("a linked SOUL.md saved = %v (%d members), want ErrLinked", err, len(tpl.Members))
	}
}
