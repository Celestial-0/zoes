package proto

import (
	"encoding/json"
	"slices"
	"strings"
	"testing"
)

func decodeBotVerb(t *testing.T, raw string) ClientMessage {
	t.Helper()
	m, err := DecodeClient([]byte(raw))
	if err != nil {
		t.Fatalf("%s: %v", raw, err)
	}
	return m
}

// The bots.v2 client verbs are exactly these.
func TestTheBotsV2VerbsAreTheKnownList(t *testing.T) {
	want := []string{"bot.activity", "bot.attachment", "bot.attachment.put", "bot.connector.delete", "bot.connector.set", "bot.create", "bot.delete", "bot.file.read", "bot.file.write", "bot.goal.close", "bot.kickoff.retry", "bot.library", "bot.memory", "bot.memory.set", "bot.memory.suggest", "bot.memory.undo", "bot.open", "bot.pin", "bot.proof", "bot.react", "bot.read", "bot.skill.approve", "bot.skill.reject", "bot.stop", "bot.suggestion.dismiss", "bot.thread", "bot.ticket.hand", "bot.timeline", "bot.update", "bot.worker.stop", "bots.stop",
		"draft.accept", "draft.dismiss", "group.create", "group.delete", "group.move", "group.update", "template.delete", "template.list", "template.save"}
	if got := BotVerbs(); !slices.Equal(got, want) {
		t.Fatalf("BotVerbs = %v\nwant %v", got, want)
	}
}

// The six Phase 1 codes are the plan's strings, which clients compare with their own constants.
func TestTheBotsV2CodesAreThePlansStrings(t *testing.T) {
	got := []string{CodeBotExists, CodeUnknownBot, CodeUnknownGroup, CodeStaleFile, CodeDraftGone, CodeOwnLoginNotAcknowledged}
	want := []string{"bot_exists", "unknown_bot", "unknown_group", "stale_file", "draft_gone", "own_login_not_acknowledged"}
	if !slices.Equal(got, want) {
		t.Fatalf("codes = %v, want %v", got, want)
	}
}

func TestABotCreateCarriesItsNameJobAndIdentity(t *testing.T) {
	m := decodeBotVerb(t, `{"type":"bot.create","id":"r1","name":"SEO watcher","hostId":"h1","project":"/Users/me/site","template":"seo","job":"Watch rankings weekly","avatar":"sparkles","githubIdentity":"owner","ackOwnLogin":true}`)
	if m.Name != "SEO watcher" || m.HostID != "h1" || m.Project != "/Users/me/site" || m.Template != "seo" || m.Job != "Watch rankings weekly" ||
		m.Avatar != "sparkles" || m.GitHubIdentity != IdentityOwner || !m.AckOwnLogin {
		t.Fatalf("bot.create = %+v", m)
	}
	if bare := decodeBotVerb(t, `{"type":"bot.create","id":"r2","name":"Scout"}`); bare.GitHubIdentity != "" || bare.AckOwnLogin || bare.Project != "" {
		t.Fatalf("a bare bot.create = %+v", bare)
	}
}

func TestABotUpdateCarriesOnlyTheFieldsItChanges(t *testing.T) {
	m := decodeBotVerb(t, `{"type":"bot.update","id":"r1","botId":"bot_a","patch":{"name":"Ranker","model":"","access":"edits","paused":true,"tools":["Read","Grep"],"disallowedTools":["Bash(git push *)"]}}`)
	p := m.BotPatch
	if m.BotID != "bot_a" || p == nil || *p.Name != "Ranker" || *p.Model != "" || *p.Access != "edits" || !*p.Paused ||
		!slices.Equal(*p.Tools, []string{"Read", "Grep"}) || !slices.Equal(*p.DisallowedTools, []string{"Bash(git push *)"}) {
		t.Fatalf("bot.update = %+v, patch %+v", m, p)
	}
	if p.Project != nil || p.Effort != nil || p.GitHubIdentity != nil || p.Avatar != nil || p.Askers != nil || p.AllTools {
		t.Fatalf("fields the client did not send were set: %+v", p)
	}
	back := decodeBotVerb(t, `{"type":"bot.update","id":"r2","botId":"bot_a","patch":{"allTools":true,"githubIdentity":""}}`).BotPatch
	if !back.AllTools || back.Tools != nil || *back.GitHubIdentity != "" {
		t.Fatalf("back to every tool and the group's identity: %+v", back)
	}
}

func TestBotRefsFilesAndSkillsDecode(t *testing.T) {
	if m := decodeBotVerb(t, `{"type":"bot.delete","id":"r1","botId":"bot_a"}`); m.BotID != "bot_a" {
		t.Fatalf("bot.delete = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"bot.open","id":"r1","botId":"bot_a"}`); m.BotID != "bot_a" {
		t.Fatalf("bot.open = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"bot.file.read","id":"r1","botId":"bot_a","path":"skills/seo/SKILL.md"}`); m.Path != "skills/seo/SKILL.md" {
		t.Fatalf("bot.file.read = %+v", m)
	}
	w := decodeBotVerb(t, `{"type":"bot.file.write","id":"r1","botId":"bot_a","path":"SOUL.md","content":"","baseRevision":"abc"}`)
	if w.Path != "SOUL.md" || w.Content != "" || w.BaseRevision != "abc" {
		t.Fatalf("bot.file.write = %+v", w)
	}
	if m := decodeBotVerb(t, `{"type":"bot.file.write","id":"r1","botId":"bot_a","path":"SOUL.md","content":"new","baseRevision":""}`); m.BaseRevision != "" || m.Content != "new" {
		t.Fatalf("a write of a file that does not exist yet = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"bot.skill.approve","id":"r1","botId":"bot_a","name":"weekly-report","sha":"abc"}`); m.Name != "weekly-report" || m.Sha != "abc" {
		t.Fatalf("bot.skill.approve = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"bot.skill.reject","id":"r1","botId":"bot_a","name":"weekly-report"}`); m.Name != "weekly-report" {
		t.Fatalf("bot.skill.reject = %+v", m)
	}
}

func TestAGroupCreateTakesMembersOrATemplate(t *testing.T) {
	m := decodeBotVerb(t, `{"type":"group.create","id":"r1","name":"SEO desk","project":"/Users/me/site","members":["bot_a","bot_b"],"githubIdentity":"owner","ackOwnLogin":true}`)
	if m.Name != "SEO desk" || !slices.Equal(m.Members, []string{"bot_a", "bot_b"}) || m.GitHubIdentity != IdentityOwner || !m.AckOwnLogin {
		t.Fatalf("group.create = %+v", m)
	}
	t2 := decodeBotVerb(t, `{"type":"group.create","id":"r2","name":"Crew","template":"tpl_abcdefghijklmnop","omit":["designer"],"githubIdentity":"app"}`)
	if t2.Template != "tpl_abcdefghijklmnop" || !slices.Equal(t2.Omit, []string{"designer"}) || len(t2.Members) != 0 {
		t.Fatalf("group.create from a template = %+v", t2)
	}
}

func TestGroupUpdatesRefsDraftsAndTemplatesDecode(t *testing.T) {
	u := decodeBotVerb(t, `{"type":"group.update","id":"r1","groupId":"grp_a","patch":{"members":["bot_a"]},"ackOwnLogin":false}`)
	if u.GroupID != "grp_a" || u.GroupPatch == nil || !slices.Equal(*u.GroupPatch.Members, []string{"bot_a"}) || u.GroupPatch.Name != nil {
		t.Fatalf("group.update = %+v", u)
	}
	for _, raw := range []string{`{"type":"group.delete","id":"r1","groupId":"grp_a"}`} {
		if m := decodeBotVerb(t, raw); m.GroupID != "grp_a" {
			t.Fatalf("%s = %+v", raw, m)
		}
	}
	a := decodeBotVerb(t, `{"type":"draft.accept","id":"r1","draftId":"drf_a","edits":{"bot":{"name":"Scout","soul":"Finds pages.","skills":[],"connectors":["linear"]}}}`)
	if a.DraftID != "drf_a" || a.Edits == nil || a.Edits.Kind() != DraftBot || a.Edits.Bot.Connectors[0] != "linear" {
		t.Fatalf("draft.accept = %+v", a)
	}
	if m := decodeBotVerb(t, `{"type":"draft.accept","id":"r2","draftId":"drf_a"}`); m.Edits != nil {
		t.Fatalf("draft.accept as it stands = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"bot.suggestion.dismiss","id":"r1","botId":"bot_a","suggestionId":"worker:w1"}`); m.BotID != "bot_a" || m.SuggestionID != "worker:w1" {
		t.Fatalf("bot.suggestion.dismiss = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"draft.dismiss","id":"r1","draftId":"drf_a"}`); m.DraftID != "drf_a" {
		t.Fatalf("draft.dismiss = %+v", m)
	}
	decodeBotVerb(t, `{"type":"template.list","id":"r1"}`)
	if m := decodeBotVerb(t, `{"type":"template.save","id":"r1","groupId":"grp_a","name":"SEO desk"}`); m.GroupID != "grp_a" || m.Name != "SEO desk" {
		t.Fatalf("template.save = %+v", m)
	}
	if m := decodeBotVerb(t, `{"type":"template.delete","id":"r1","templateId":"tpl_a"}`); m.TemplateID != "tpl_a" {
		t.Fatalf("template.delete = %+v", m)
	}
}

func TestABotsV2VerbMissingWhatItNeedsIsRefused(t *testing.T) {
	for _, raw := range []string{
		`{"type":"bot.create","id":"1"}`,
		`{"type":"bot.create","id":"1","name":"  "}`,
		`{"type":"bot.create","id":"1","name":"A","githubIdentity":"me"}`,
		`{"type":"bot.update","id":"1","botId":"bot_a"}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{}}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"colour":"red"}}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"access":"settings"}}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"tools":["Read"],"allTools":true}}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"name":""}}`,
		`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"askers":[""]}}`,
		`{"type":"bot.update","id":"1","patch":{"paused":true}}`,
		`{"type":"bot.delete","id":"1","botId":""}`,
		`{"type":"bot.open","id":"1"}`,
		`{"type":"bot.file.read","id":"1","botId":"bot_a","path":"../secrets.json"}`,
		`{"type":"bot.file.read","id":"1","botId":"bot_a","path":"/etc/passwd"}`,
		`{"type":"bot.file.read","id":"1","botId":"bot_a","path":"."}`,
		`{"type":"bot.file.write","id":"1","botId":"bot_a","path":"SOUL.md","content":"x"}`,
		`{"type":"bot.file.write","id":"1","botId":"bot_a","path":"SOUL.md","text":"x","baseRevision":""}`,
		`{"type":"bot.file.write","id":"1","botId":"bot_a","path":"SOUL.md","baseRevision":""}`,
		`{"type":"bot.skill.approve","id":"1","botId":"bot_a","name":"seo"}`,
		`{"type":"bot.skill.approve","id":"1","botId":"bot_a","name":"../x","sha":"abc"}`,
		`{"type":"bot.skill.reject","id":"1","botId":"bot_a","name":"SEO Notes"}`,
		`{"type":"group.create","id":"1","name":"Desk","githubIdentity":"app"}`,
		`{"type":"group.create","id":"1","name":"Desk","members":["bot_a"]}`,
		`{"type":"group.create","id":"1","name":"Desk","members":["bot_a"],"githubIdentity":""}`,
		`{"type":"group.create","id":"1","name":"Desk","members":["bot_a","bot_a"],"githubIdentity":"app"}`,
		`{"type":"group.update","id":"1","groupId":"grp_a","patch":{"githubIdentity":""}}`,
		`{"type":"group.update","id":"1","groupId":"grp_a","patch":{"members":["bot_a"],"leadBotId":"bot_a"}}`,
		`{"type":"group.update","id":"1","groupId":"grp_a","patch":{}}`,
		`{"type":"group.open","id":"1","groupId":"grp_a"}`,
		`{"type":"draft.accept","id":"1","draftId":"drf_a","edits":{"group":{"name":"G","members":[{"key":"a","botId":"bot_a"}]}}}`,
		`{"type":"draft.accept","id":"1"}`,
		`{"type":"draft.accept","id":"1","draftId":"drf_a","edits":{}}`,
		`{"type":"draft.accept","id":"1","draftId":"drf_a","edits":{"skill":{"name":"seo","body":"x"},"bot":{"name":"A","soul":"","skills":[],"connectors":[]}}}`,
		`{"type":"draft.dismiss","id":"1","draftId":""}`,
		`{"type":"bot.suggestion.dismiss","id":"1","botId":"bot_a"}`,
		`{"type":"bot.suggestion.dismiss","id":"1","suggestionId":"worker:w1"}`,
		`{"type":"template.save","id":"1","groupId":"grp_a"}`,
		`{"type":"template.delete","id":"1"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Errorf("decoded %s", raw)
		}
	}
}

func TestADraftIsValidWithOneKindAndValidNames(t *testing.T) {
	scout := &BotDraft{Name: "Scout", Soul: "Finds pages.", Skills: []SkillDraft{{Name: "crawl", Body: "Crawl the sitemap."}}}
	for i, d := range []DraftBody{
		{Bot: scout},
		{Skill: &SkillDraft{Name: "weekly-report", Body: "Every Monday, list the pages that fell."}},
	} {
		if !d.Valid() {
			t.Errorf("good draft %d refused", i)
		}
	}
	for i, d := range []DraftBody{
		{},
		{Bot: scout, Skill: &SkillDraft{Name: "x", Body: "y"}},
		{Bot: &BotDraft{Name: " "}},
		{Bot: &BotDraft{Name: "A", Skills: []SkillDraft{{Name: "x", Body: "1"}, {Name: "x", Body: "2"}}}},
		{Bot: &BotDraft{Name: "A", Connectors: []string{""}}},
		{Skill: &SkillDraft{Name: "Weekly Report", Body: "x"}},
		{Skill: &SkillDraft{Name: "weekly", Body: " "}},
	} {
		if d.Valid() {
			t.Errorf("bad draft %d passed: %+v", i, d)
		}
	}
}

// Clients refuse null where they expect a list, so every list goes out as [] when empty.
func TestDraftSkillAndTemplateListsSendNoNull(t *testing.T) {
	for _, v := range []any{
		NewDraftList(nil),
		NewDraftList([]DraftInfo{{ID: "drf_b", Kind: DraftBot, ProposerBotID: "bot_a", Status: DraftOpen, DraftBody: DraftBody{Bot: &BotDraft{Name: "N"}}, CreatedAt: 1, ExpiresAt: 2}}),
		NewBotSkills("bot_a", nil),
		NewTemplateList("", nil),
		NewTemplateList("", []TemplateInfo{{ID: "t", Name: "T", Source: TemplateUser, GitHubIdentity: IdentityApp}}),
		NewTemplateList("", []TemplateInfo{{ID: "t", Name: "T", Source: TemplateUser, GitHubIdentity: IdentityApp,
			Members: []TemplateMemberInfo{{Key: "pm", Name: "PM"}}}}),
	} {
		raw, err := json.Marshal(v)
		if err != nil {
			t.Fatal(err)
		}
		if strings.Contains(string(raw), "null") {
			t.Errorf("sent null: %s", raw)
		}
	}
}

// What accept made goes out as an object, so the desktop can open the new bot; an open draft has no result.
func TestADraftsResultNamesTheNewBot(t *testing.T) {
	accepted := DraftInfo{ID: "drf_a", Kind: DraftBot, ProposerBotID: "bot_a", Status: DraftAccepted,
		DraftBody: DraftBody{Bot: &BotDraft{Name: "N"}},
		Result:    &DraftResult{BotIDs: []string{"bot_b"}}, CreatedAt: 1, ExpiresAt: 2}
	raw, err := json.Marshal(NewDraftList([]DraftInfo{accepted}))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(raw), `"result":{"botIds":["bot_b"]}`) {
		t.Fatalf("accepted draft = %s", raw)
	}
	accepted.Status, accepted.Result = DraftOpen, nil
	if raw, _ := json.Marshal(accepted); strings.Contains(string(raw), "result") {
		t.Fatalf("open draft = %s", raw)
	}
}

// A file's revision is the sha256 of its bytes in hex, so a client and pocketd agree on it without asking.
func TestAFileRevisionIsTheSha256OfItsBytes(t *testing.T) {
	if got := FileRevision([]byte("hello")); got != "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824" {
		t.Fatalf("FileRevision(hello) = %s", got)
	}
}

func TestASkillNameIsAFolderNameInKebabCase(t *testing.T) {
	for _, ok := range []string{"seo", "weekly-report", "a1"} {
		if !ValidSkillName(ok) {
			t.Errorf("%q refused", ok)
		}
	}
	for _, bad := range []string{"", "-x", "Weekly", "a b", "../x", "a/b", strings.Repeat("a", 65)} {
		if ValidSkillName(bad) {
			t.Errorf("%q passed", bad)
		}
	}
}

// Every bots.v2 client verb has a hand-written golden, which the TS schema and the Swift kit decode too.
func TestEveryBotsV2VerbHasAGolden(t *testing.T) {
	seen := map[string]bool{}
	for _, name := range []string{"bot_create", "bot_create_bare", "bot_create_from_automation", "bot_connector_set", "bot_connector_delete", "bot_update", "bot_update_all_tools", "bot_update_code_work", "bot_update_ticket_quiet", "bot_update_ticket_only_found", "bot_update_tickets", "bot_update_bot_wakes", "bot_update_harness", "bot_update_host", "bot_update_host_here", "bot_delete", "bot_open", "bot_kickoff_retry", "bot_activity", "bot_attachment", "bot_read", "bot_timeline", "bot_timeline_before", "bot_memory", "bot_memory_set_state", "bot_memory_set_text", "bot_memory_set_forget", "bot_memory_set_project", "bot_memory_suggest", "bot_memory_undo", "bot_thread", "bot_ticket_hand", "bot_react", "bot_pin", "bot_library", "bot_library_search", "bot_attachment_put", "bot_stop", "bots_stop", "bot_worker_stop", "bot_proof", "bot_goal_close", "bot_suggestion_dismiss", "bot_update_reviews",
		"bot_file_read", "bot_file_write", "bot_skill_approve", "bot_skill_reject", "group_create", "group_create_template",
		"group_update", "group_move", "group_move_out", "group_delete", "draft_accept", "draft_accept_as_is", "draft_dismiss", "template_list",
		"template_save", "template_delete"} {
		m, err := DecodeClient(golden(t, "client", name+".json"))
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		seen[m.Type] = true
	}
	for _, verb := range BotVerbs() {
		if !seen[verb] {
			t.Errorf("%s has no golden", verb)
		}
	}
}

func TestABotConnectorSetCarriesItsConfigAndSecrets(t *testing.T) {
	m := decodeBotVerb(t, `{"type":"bot.connector.set","id":"r1","botId":"bot_a","name":"linear","config":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"{{secret:TOKEN}}"}},"secrets":{"TOKEN":"Bearer lin_123"}}`)
	if m.BotID != "bot_a" || m.Name != "linear" || m.Secrets["TOKEN"] != "Bearer lin_123" || !strings.Contains(string(m.Config), `"{{secret:TOKEN}}"`) {
		t.Fatalf("bot.connector.set = %+v", m)
	}
	if bare := decodeBotVerb(t, `{"type":"bot.connector.set","id":"r2","botId":"bot_a","name":"files","config":{"command":"npx"}}`); bare.Secrets != nil {
		t.Fatalf("a set with no secrets = %+v", bare)
	}
	if m := decodeBotVerb(t, `{"type":"bot.connector.delete","id":"r3","botId":"bot_a","name":"linear"}`); m.BotID != "bot_a" || m.Name != "linear" {
		t.Fatalf("bot.connector.delete = %+v", m)
	}
}

// The decoder refuses a connector verb's shape; what a config may hold is botstore's rule.
func TestABotConnectorVerbWithoutItsPartsIsMalformed(t *testing.T) {
	for _, raw := range []string{
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","name":"x"}`,
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","name":"x","config":["npx"]}`,
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","name":"x","config":null}`,
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","config":{"command":"npx"}}`,
		`{"type":"bot.connector.set","id":"1","name":"x","config":{"command":"npx"}}`,
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","name":"x","config":{"command":"npx"},"secrets":{"K":""}}`,
		`{"type":"bot.connector.set","id":"1","botId":"bot_a","name":"x","config":{"command":"npx"},"secrets":{"K":1}}`,
		`{"type":"bot.connector.delete","id":"1","botId":"bot_a"}`,
		`{"type":"bot.connector.delete","id":"1","name":"x"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Errorf("%s decoded", raw)
		}
	}
}

func TestABotPatchQuietingAChangeNoTicketMakesIsMalformed(t *testing.T) {
	if _, err := DecodeClient([]byte(`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"ticketQuiet":["inReview"]}}`)); err == nil {
		t.Error("ticketQuiet inReview decoded")
	}
	if _, err := DecodeClient([]byte(`{"type":"bot.update","id":"1","botId":"bot_a","patch":{"ticketQuiet":[]}}`)); err != nil {
		t.Errorf("ticketQuiet [] = %v", err)
	}
}

// bot.memory.set carries exactly one change: a state the owner may set, a text, or forget.
func TestABotMemorySetCarriesExactlyOneChange(t *testing.T) {
	if m := decodeBotVerb(t, string(golden(t, "client", "bot_memory_set_state.json"))); m.FactID != "mem-1" || m.FactState != "kept" || m.Text != "" || m.Forget {
		t.Fatalf("bot.memory.set = %+v", m)
	}
	for _, raw := range []string{
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","factId":"mem-1"}`,
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","factId":"mem-1","forget":false}`,
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","factId":"mem-1","state":"new"}`,
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","factId":"mem-1","state":"kept","forget":true}`,
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","factId":"mem-1","state":"kept","text":"x"}`,
		`{"type":"bot.memory.set","id":"1","botId":"bot_a","state":"kept"}`,
		`{"type":"bot.memory.undo","id":"1","botId":"bot_a"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Errorf("%s decoded", raw)
		}
	}
}

func TestABotUpdateSwitchesItsHarnessAndItsWorkers(t *testing.T) {
	m, err := DecodeClient(golden(t, "client", "bot_update_harness.json"))
	if err != nil {
		t.Fatal(err)
	}
	p := m.BotPatch
	if p == nil || p.Agent == nil || *p.Agent != "codex" || p.Workers == nil || !slices.Equal(*p.Workers, []string{"codex", "claude"}) {
		t.Fatalf("bot.update harness = %+v", p)
	}
}

func TestABotUpdateMovesItToAHostOrBackHere(t *testing.T) {
	for name, want := range map[string]string{"bot_update_host": "devbox", "bot_update_host_here": ""} {
		m, err := DecodeClient(golden(t, "client", name+".json"))
		if err != nil {
			t.Fatal(err)
		}
		if p := m.BotPatch; p == nil || p.Host == nil || *p.Host != want {
			t.Fatalf("%s = %+v", name, p)
		}
	}
	if _, err := DecodeClient([]byte(`{"type":"bot.update","id":"1","botId":"b","patch":{"host":"devbox/a1"}}`)); err == nil {
		t.Fatal("a session id took as a host")
	}
}

// bot.memory.set scopes a fact with project, "" for every Project, as its one change.
func TestBotMemorySetScopesAFactAsItsOneChange(t *testing.T) {
	if m := decodeBotVerb(t, `{"type":"bot.memory.set","id":"r","botId":"b","factId":"f","project":""}`); m.FactProject == nil || *m.FactProject != "" {
		t.Fatalf("project \"\" = %v", m.FactProject)
	}
	if m := decodeBotVerb(t, `{"type":"bot.memory.set","id":"r","botId":"b","factId":"f","text":"x"}`); m.FactProject != nil {
		t.Fatalf("no project = %v", *m.FactProject)
	}
	for _, bad := range []string{
		`{"type":"bot.memory.set","id":"r","botId":"b","factId":"f","project":"p1","text":"x"}`,
		`{"type":"bot.memory.set","id":"r","botId":"b","factId":"f","project":1}`,
		`{"type":"bot.memory.suggest","id":"r","botId":"b","text":"x"}`,
	} {
		if _, err := DecodeClient([]byte(bad)); err == nil {
			t.Errorf("%s decoded", bad)
		}
	}
}
