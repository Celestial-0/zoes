package bots

import (
	"bytes"
	"encoding/json"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/statedb/dbtest"
)

// userTemplate is a saved group: two members, one approved skill, a connector name and a
// paused weekly check.
func userTemplate(id string) botstore.Template {
	return botstore.Template{ID: id, Name: "SEO desk", Description: "Watches a site's search ranking.",
		Identity: botstore.IdentityApp,
		Members: []botstore.TemplateMember{
			{Key: "seo", Name: "SEO", Model: "sonnet", Access: "edits", Tools: []string{"Read", "WebFetch"},
				DisallowedTools: []string{"Bash"}, Soul: []byte("I watch rankings.\n"),
				Skills:     map[string][]byte{"audit/SKILL.md": []byte("---\nname: audit\n---\nCheck titles.\n")},
				Connectors: []string{"search-console"},
				Automations: []botstore.TemplateAutomation{{Name: "Weekly check", Prompt: "Check the ranking.", Provider: "claude",
					Schedule: json.RawMessage(`{"kind":"days","days":[1],"time":"09:00"}`)}}},
			{Key: "content", Name: "Content", Access: "ask", Soul: []byte("I write posts.\n"), Skills: map[string][]byte{}},
		}}
}

// A template written to a folder reads back as it was saved, and the folder holds no NOTES.md.
func TestATemplateWrittenToAFolderReadsBackAsItWasSaved(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "templates", "tpl_abcdefghijklmnop")
	want := userTemplate("tpl_abcdefghijklmnop")
	if err := Write(dir, want); err != nil {
		t.Fatal(err)
	}
	got, err := ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("read back\n%+v\nwant\n%+v", got, want)
	}
	if _, err := os.Stat(filepath.Join(dir, "NOTES.md")); !os.IsNotExist(err) {
		t.Fatalf("a saved template has a NOTES.md: %v", err)
	}
	if err := Write(dir, want); err == nil {
		t.Fatal("wrote over a saved template")
	}
	if left, _ := filepath.Glob(filepath.Join(filepath.Dir(dir), ".save-*")); len(left) != 0 {
		t.Fatalf("left %v", left)
	}
}

// Only a folder named as a saved template's id reads, and Write refuses a folder its template isn't named for.
func TestAUserTemplateIsReadOnlyFromAFolderNamedAsASavedTemplatesID(t *testing.T) {
	root := t.TempDir()
	for _, id := range []string{"crew", "tpl_ABCDEFGHIJKLMNOP", "tpl_short", "../tpl_abcdefghijklmnop"} {
		if _, err := ReadDir(filepath.Join(root, id)); err == nil {
			t.Errorf("ReadDir(%q) read", id)
		}
	}
	if err := Write(filepath.Join(root, "tpl_abcdefghijklmnop"), userTemplate("tpl_qrstuvwxyz234567")); err == nil {
		t.Fatal("wrote a template into another id's folder")
	}
	bad := userTemplate("tpl_abcdefghijklmnop")
	bad.Members[0].Skills = map[string][]byte{"../escape/SKILL.md": []byte("x")}
	if err := Write(filepath.Join(root, "tpl_abcdefghijklmnop"), bad); err == nil {
		t.Fatal("wrote a skill outside its member's folder")
	}
	if entries, _ := os.ReadDir(root); len(entries) != 0 {
		t.Fatalf("left %v", entries)
	}
}

// A group with memory and notes, saved as a template, has neither; it lists and reads back by id.
func TestAGroupSavedAsATemplateHasNoMemoryOrNotesAndListsAndReadsBack(t *testing.T) {
	state := t.TempDir()
	s := botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), state, os.RemoveAll)
	seo, err := s.CreateBot(botstore.Bot{Name: "SEO"}, []byte("I watch rankings."), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	content, err := s.CreateBot(botstore.Bot{Name: "Content"}, []byte("I write posts."), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	g, err := s.CreateGroup(botstore.Group{Name: "Marketing"}, []string{seo.ID, content.ID}, 2)
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range []string{filepath.Join(botstore.BotDir(state, seo.ID), "MEMORY.md"), filepath.Join(botstore.GroupDir(state, g), "NOTES.md")} {
		if err := os.WriteFile(p, []byte("The site is example.com."), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	tpl, _, err := s.TemplateOf(g.ID)
	if err != nil {
		t.Fatal(err)
	}
	id, err := Save(s, tpl, " Marketing kit ", 3)
	if err != nil {
		t.Fatal(err)
	}

	dir := filepath.Join(state, "templates", id)
	var files []string
	filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			rel, _ := filepath.Rel(dir, p)
			files = append(files, filepath.ToSlash(rel))
			if b, _ := os.ReadFile(p); bytes.Contains(b, []byte("example.com")) {
				t.Errorf("%s carries the group's memory or notes", rel)
			}
		}
		return nil
	})
	slices.Sort(files)
	if want := []string{"members/content/SOUL.md", "members/seo/SOUL.md", "template.json"}; !slices.Equal(files, want) {
		t.Fatalf("files %v, want %v", files, want)
	}

	ts, err := List(s)
	if err != nil {
		t.Fatal(err)
	}
	if len(ts) != 1 || ts[0].ID != id || ts[0].Name != "Marketing kit" {
		t.Fatalf("list = %+v", ts)
	}
	got, err := Find(s, id)
	if err != nil || string(got.Members[1].Soul) != "I write posts." {
		t.Fatalf("find = %+v, %v", got, err)
	}
	if _, err := Find(s, "tpl_aaaaaaaaaaaaaaaa"); err == nil {
		t.Fatal("found a template nobody saved")
	}
	if err := s.DeleteTemplate(id); err != nil {
		t.Fatal(err)
	}
	if ts, _ := List(s); len(ts) != 0 {
		t.Fatalf("list after delete = %+v", ts)
	}
}
