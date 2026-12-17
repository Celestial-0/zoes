package wsserver

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// templates is the template.list answering id ("" for the next push), skipping other frames.
func (r *groupRig) templates(id string) []map[string]any {
	r.p.t.Helper()
	for range 20 {
		m := r.p.recv()
		if m["type"] == "template.list" && (m["id"] == id || (id == "" && m["id"] == nil)) {
			var out []map[string]any
			for _, t := range m["templates"].([]any) {
				out = append(out, t.(map[string]any))
			}
			return out
		}
	}
	r.p.t.Fatalf("no template.list %q", id)
	return nil
}

func (r *groupRig) groupNamed(t *testing.T, name string) botstore.Group {
	t.Helper()
	gs, err := r.store.Groups()
	if err != nil {
		t.Fatal(err)
	}
	for _, g := range gs {
		if g.Name == name {
			return g
		}
	}
	t.Fatalf("no group %q", name)
	return botstore.Group{}
}

// An owner with no templates saves a group as one, sees it, makes a group from it and deletes it.
func TestAnOwnerSavesAGroupAsATemplateMakesAGroupFromItAndDeletesIt(t *testing.T) {
	r := groupServer(t)
	if ts := r.templates(""); len(ts) != 0 {
		t.Fatalf("hello templates = %v", ts)
	}
	crew, err := r.store.CreateGroup(botstore.Group{Name: "Crew"}, []string{r.ana.ID, r.ben.ID}, 5)
	if err != nil {
		t.Fatal(err)
	}

	r.p.send(fmt.Sprintf(`{"type":"template.save","id":"s1","groupId":%q,"name":"Crew kit"}`, crew.ID))
	if m := r.reply("s1"); m["type"] != "ack" {
		t.Fatalf("save = %v", m)
	}
	r.p.send(`{"type":"template.list","id":"l1"}`)
	ts := r.templates("l1")
	if len(ts) != 1 {
		t.Fatalf("templates = %v", ts)
	}
	kit := ts[0]
	ms := kit["members"].([]any)
	if kit["source"] != "user" || kit["name"] != "Crew kit" || kit["lead"] != nil || len(ms) != 2 ||
		ms[0].(map[string]any)["name"] != "Ana" || ms[1].(map[string]any)["key"] != "ben" {
		t.Fatalf("saved = %v", kit)
	}

	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"g1","name":"Crew 2","template":%q,"project":%q,"githubIdentity":"app"}`, kit["id"], r.project))
	if m := r.reply("g1"); m["type"] != "ack" {
		t.Fatalf("create = %v", m)
	}
	g := r.groupNamed(t, "Crew 2")
	if got := r.memberNames(t, g.ID); !slices.Equal(got, []string{"Ana 2", "Ben 2"}) {
		t.Fatalf("members = %v", got)
	}
	made, _ := r.store.Members(g.ID)
	if g.Template != kit["id"] || g.Project != r.id || !made[0].FirstRun || !made[1].FirstRun {
		t.Fatalf("group %+v, bots %+v", g, made)
	}

	r.p.send(fmt.Sprintf(`{"type":"template.delete","id":"d1","templateId":%q}`, kit["id"]))
	if m := r.reply("d1"); m["type"] != "ack" {
		t.Fatalf("delete = %v", m)
	}
	r.p.send(`{"type":"template.list","id":"l2"}`)
	if ts := r.templates("l2"); len(ts) != 0 {
		t.Fatalf("templates after delete = %v", ts)
	}
}

// savedKit saves a hand-made group "Crew" of Ana (lead) and Ben as the owner's template "Crew kit" and gives its id.
func (r *groupRig) savedKit(t *testing.T) string {
	t.Helper()
	r.templates("")
	crew, err := r.store.CreateGroup(botstore.Group{Name: "Crew"}, []string{r.ana.ID, r.ben.ID}, 5)
	if err != nil {
		t.Fatal(err)
	}
	r.p.send(fmt.Sprintf(`{"type":"template.save","id":"s1","groupId":%q,"name":"Crew kit"}`, crew.ID))
	if m := r.reply("s1"); m["type"] != "ack" {
		t.Fatalf("save = %v", m)
	}
	r.p.send(`{"type":"template.list","id":"l1"}`)
	ts := r.templates("l1")
	return ts[len(ts)-1]["id"].(string)
}

// Deleting a group made from a template keeps its bots and their memory, as deleting any group does.
func TestDeletingAGroupMadeFromATemplateKeepsItsBots(t *testing.T) {
	r := groupServer(t)
	kit := r.savedKit(t)
	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"g1","name":"Crew 2","template":%q,"project":%q,"githubIdentity":"app"}`, kit, r.project))
	if m := r.reply("g1"); m["type"] != "ack" {
		t.Fatalf("create = %v", m)
	}
	g := r.groupNamed(t, "Crew 2")
	made, _ := r.store.Members(g.ID)
	mem := filepath.Join(r.store.Dir(made[0].ID), "MEMORY.md")
	if err := os.WriteFile(mem, []byte("what Ana 2 learned"), 0o600); err != nil {
		t.Fatal(err)
	}
	before, _ := r.store.Bots()
	r.p.send(fmt.Sprintf(`{"type":"group.delete","id":"d1","groupId":%q}`, g.ID))
	if m := r.reply("d1"); m["type"] != "ack" {
		t.Fatalf("delete = %v", m)
	}
	if _, err := r.store.Group(g.ID); !errors.Is(err, botstore.ErrUnknown) {
		t.Fatal(err)
	}
	after, _ := r.store.Bots()
	if _, err := os.Stat(mem); len(after) != len(before) || err != nil {
		t.Fatalf("group.delete took the group's bots: %d bots before, %d after; %s's MEMORY.md: %v", len(before), len(after), made[0].Name, err)
	}
}

// An unknown template can't be deleted, an unknown group can't be saved, and a member the template does not have
// can't be left out.
func TestTemplateRequestsTheStoreCantServeAreRefused(t *testing.T) {
	r := groupServer(t)
	kit := r.savedKit(t)
	r.p.send(`{"type":"template.delete","id":"d1","templateId":"tpl_qrstuvwxyz234567"}`)
	if m := r.reply("d1"); m["type"] != "error" {
		t.Fatalf("deleted an unknown template: %v", m)
	}
	r.p.send(`{"type":"template.save","id":"s1","groupId":"grp_nope","name":"Kit"}`)
	if m := r.reply("s1"); m["type"] != "error" || m["code"] != proto.CodeUnknownGroup {
		t.Fatalf("saved an unknown group: %v", m)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"g1","name":"House","template":%q,"omit":["boss"],"githubIdentity":"app"}`, kit))
	if m := r.reply("g1"); m["type"] != "error" {
		t.Fatalf("left out an unknown member: %v", m)
	}
	if gs, _ := r.store.Groups(); len(gs) != 1 {
		t.Fatalf("groups = %+v", gs)
	}
}

// A template keeps what an automation runs and when, never whether it is on, who turned it on, its session, folder
// or webhook secret; a group made from it gets the automation off, as its new bot's, in the group's project.
func TestAnAutomationGoesIntoATemplateAsADefinitionAndComesOutPaused(t *testing.T) {
	on := proto.Automation{ID: "a1", Name: "Weekly check", Prompt: "Check the ranking.", Provider: "claude", Folder: "/old-site",
		Schedule: proto.Schedule{Kind: "days", Days: []int{1}, Time: "09:00"}, Enabled: true, NextRunAt: 9, Access: "edits",
		Model: "sonnet", Bound: "term-1", BotID: "bot_old", CreatedByBot: "bot_old", EnabledBy: "owner", EnabledAt: 3,
		Webhook: true, WebhookSecret: "s3cret", WebhookToken: "tok3n"}
	other := proto.Automation{ID: "a2", Name: "Not its own", BotID: "bot_else"}
	kept := templateAutomations([]proto.Automation{on, other}, "bot_old")
	if len(kept) != 1 {
		t.Fatalf("kept %+v", kept)
	}
	raw, _ := json.Marshal(kept[0])
	for _, leak := range []string{"s3cret", "tok3n", "term-1", "owner", "/old-site", "bot_old"} {
		if bytes.Contains(raw, []byte(leak)) {
			t.Errorf("the template keeps %q: %s", leak, raw)
		}
	}
	got, err := pausedAutomation(kept[0], "bot_new", "/new-site")
	if err != nil {
		t.Fatal(err)
	}
	want := proto.Automation{Name: "Weekly check", Prompt: "Check the ranking.", Provider: "claude", Folder: "/new-site",
		Schedule: on.Schedule, Access: "edits", Model: "sonnet", Webhook: true, BotID: "bot_new"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("made\n%+v\nwant\n%+v", got, want)
	}
}

// A SOUL.md a run turned into a link to the secret store refuses template.save, and nothing under templates/ holds
// the secret: no bot made later can be given it.
func TestTemplateSaveRefusesASoulSymlinkToTheSecretStore(t *testing.T) {
	r := groupServer(t)
	state := filepath.Dir(filepath.Dir(r.store.Dir(r.ana.ID)))
	if err := os.WriteFile(filepath.Join(state, "secrets.json"), []byte(`{"anywhere/bot/linear/TOKEN":"sk-test-123"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	soul := filepath.Join(r.store.Dir(r.ana.ID), "SOUL.md")
	if err := os.Remove(soul); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("../../secrets.json", soul); err != nil {
		t.Fatal(err)
	}
	crew, err := r.store.CreateGroup(botstore.Group{Name: "Crew"}, []string{r.ana.ID, r.ben.ID}, 5)
	if err != nil {
		t.Fatal(err)
	}
	r.p.send(fmt.Sprintf(`{"type":"template.save","id":"s1","groupId":%q,"name":"Crew kit"}`, crew.ID))
	if m := r.reply("s1"); m["type"] != "error" {
		t.Fatalf("save = %v, want it refused", m)
	}
	filepath.WalkDir(filepath.Join(state, "templates"), func(p string, d os.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			if b, _ := os.ReadFile(p); bytes.Contains(b, []byte("sk-test-123")) {
				t.Errorf("%s holds the secret", p)
			}
		}
		return nil
	})
}
