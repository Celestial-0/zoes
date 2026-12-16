package wsserver

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

// Own login needs its warning acknowledged on bot.create, and on a bot.update that moves a bot onto it.
func TestBotCreateOrUpdateToOwnLoginNeedsTheWarningAcknowledged(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Mine", "githubIdentity": "owner"}); m["code"] != proto.CodeOwnLoginNotAcknowledged {
		t.Fatalf("create without the ack = %v", m)
	}
	if m := h.ask("c2", map[string]any{"type": "bot.create", "name": "Mine", "githubIdentity": "owner", "ackOwnLogin": true}); m["type"] != "ack" {
		t.Fatalf("create with the ack = %v", m)
	}
	h.ask("c3", map[string]any{"type": "bot.create", "name": "Other"})
	other := h.bot("Other")
	if m := h.ask("u1", map[string]any{"type": "bot.update", "botId": other.ID, "patch": map[string]any{"githubIdentity": "owner"}}); m["code"] != proto.CodeOwnLoginNotAcknowledged {
		t.Fatalf("update without the ack = %v", m)
	}
	if m := h.ask("u2", map[string]any{"type": "bot.update", "botId": other.ID, "patch": map[string]any{"githubIdentity": "owner"}, "ackOwnLogin": true}); m["type"] != "ack" {
		t.Fatalf("update with the ack = %v", m)
	}
	if m := h.ask("u3", map[string]any{"type": "bot.update", "botId": h.bot("Mine").ID, "patch": map[string]any{"name": "Mine too"}}); m["type"] != "ack" {
		t.Fatalf("an edit of a bot already on own login = %v", m)
	}
}

// allTools puts a bot back on every built-in tool.
func TestBotUpdateWithAllToolsClearsTheToolList(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout"})
	id := h.bot("Scout").ID
	h.ask("u1", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"tools": []string{"Read"}}})
	if got := h.bot("Scout").Tools; strings.Join(got, ",") != "Read" {
		t.Fatalf("tools = %v", got)
	}
	if m := h.ask("u2", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"allTools": true}}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	if got := h.bot("Scout").Tools; got != nil {
		t.Fatalf("tools = %v, want every tool (nil)", got)
	}
}

// botWakes replaces the bot's hand-off rules; a rule for a bot that isn't here or for the bot itself is refused.
func TestBotUpdateSetsTheHandOffRulesAndRefusesOnesItCannotKeep(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "CI Watch"})
	h.ask("c2", map[string]any{"type": "bot.create", "name": "Dep Review"})
	ci, dep := h.bot("CI Watch"), h.bot("Dep Review")
	rule := func(from string) map[string]any {
		return map[string]any{"botWakes": []map[string]any{{"from": from, "about": "a failing test", "answerWithinHours": 24, "enabled": true}}}
	}
	if m := h.ask("u1", map[string]any{"type": "bot.update", "botId": ci.ID, "patch": rule(dep.ID)}); m["type"] != "ack" {
		t.Fatalf("a rule = %v", m)
	}
	if got := h.bot("CI Watch").BotWakes; len(got) != 1 || got[0].From != dep.ID || !got[0].Enabled || got[0].AnswerWithinHours != 24 {
		t.Fatalf("rules = %+v", got)
	}
	for _, from := range []string{ci.ID, "bot_gone"} {
		if m := h.ask("u2", map[string]any{"type": "bot.update", "botId": ci.ID, "patch": rule(from)}); m["type"] != "error" {
			t.Fatalf("a rule from %s = %v", from, m)
		}
	}
	if m := h.ask("u3", map[string]any{"type": "bot.update", "botId": ci.ID, "patch": map[string]any{"botWakes": []any{}}}); m["type"] != "ack" {
		t.Fatalf("no rules = %v", m)
	}
	if got := h.bot("CI Watch").BotWakes; len(got) != 0 {
		t.Fatalf("rules = %+v", got)
	}
}

// A bot made from a one-member template takes that member's soul (after the job), skills, model, access and tools;
// a template of more members is provenance only.
func TestABotFromAOneMemberTemplateTakesItsMembersSoulSkillsAndSettings(t *testing.T) {
	tpl := botstore.Template{ID: "tpl_seo", Members: []botstore.TemplateMember{{Key: "seo", Name: "SEO", Model: "sonnet",
		Effort: "high", Access: "edits", Tools: []string{"Read"}, Soul: []byte("I watch rankings.\n"),
		Skills: map[string][]byte{"crawl/SKILL.md": []byte("x")}}}}
	b := botstore.Bot{Name: "Ranker"}
	soul, skills := fromTemplate(&b, tpl, "Watch our blog")
	if b.Name != "Ranker" || b.TemplateKey != "seo" || b.Model != "sonnet" || b.Effort != "high" || b.Access != "edits" || strings.Join(b.Tools, ",") != "Read" {
		t.Fatalf("bot = %+v", b)
	}
	if string(soul) != "Watch our blog\n\nI watch rankings.\n" || string(skills["crawl/SKILL.md"]) != "x" {
		t.Fatalf("soul %q, skills %v", soul, skills)
	}
	if soul, _ := fromTemplate(&botstore.Bot{}, tpl, ""); string(soul) != "I watch rankings.\n" {
		t.Fatalf("soul with no job = %q", soul)
	}
	dev := botstore.Bot{Name: "Dev"}
	soul, skills = fromTemplate(&dev, botstore.Template{ID: "tpl_abcdefghijklmnop", Members: make([]botstore.TemplateMember, 2)}, "Build it")
	if dev.Model != "" || dev.TemplateKey != "" || skills != nil || string(soul) != string(botstore.StarterSoul("Build it")) {
		t.Fatalf("a bot named after a template of two: %+v, soul %q, skills %v", dev, soul, skills)
	}
}

// botsHost is an owner connection that speaks bots.v2 to a server with a bot store and one listed project.
type botsHost struct {
	db      *sql.DB
	t       *testing.T
	store   *botstore.Store
	state   string
	project string // the listed project's path
	p       *phone

	mu      sync.Mutex
	trashed []string
}

// newBotsHost is a server with a bot store and one listed project, opts applied to it, and a phone on bots.v2.
func newBotsHost(t *testing.T, opts ...func(*Server)) *botsHost {
	t.Helper()
	h := &botsHost{t: t, project: t.TempDir(), state: filepath.Join(t.TempDir(), "state")}
	_, _, h.p = local(t, peer.OwnerOf(1), append([]func(*Server){func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(h.project, nil); err != nil {
			t.Fatal(err)
		}
		h.db = db
		h.store = botstore.Open(db, h.state, func(path string) error {
			h.mu.Lock()
			h.trashed = append(h.trashed, path)
			h.mu.Unlock()
			return os.RemoveAll(path)
		})
		s.Bots, s.Registry = h.store, reg
	}}, opts...)...)
	helloWith(h.p, proto.CapBotsV2, proto.CapDelivery)
	return h
}

// ask sends msg (a JSON object without its id) as request id and gives the reply to it, skipping the lists the
// feed pushes meanwhile.
func (h *botsHost) ask(id string, msg map[string]any) map[string]any {
	h.t.Helper()
	msg["id"] = id
	raw, err := json.Marshal(msg)
	if err != nil {
		h.t.Fatal(err)
	}
	h.p.send(string(raw))
	for range 100 {
		if m := h.p.recv(); m["id"] == id {
			return m
		}
	}
	h.t.Fatalf("no reply to %s", id)
	return nil
}

func (h *botsHost) bot(name string) botstore.Bot {
	h.t.Helper()
	b, err := h.store.BotByName(name)
	if err != nil {
		h.t.Fatalf("bot %s: %v", name, err)
	}
	return b
}

func TestBotCreateMakesTheBotAndItsFolderWithTheJobAsTheSoulsFirstParagraph(t *testing.T) {
	h := newBotsHost(t)
	job := "Watch our search rankings every morning and tell me what moved."
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "SEO watcher", "job": job, "avatar": "owl", "hostId": "mac-1"}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	b := h.bot("SEO watcher")
	if b.Project != "" || b.Avatar != "owl" || !b.FirstRun || b.GitHubIdentity != "" || b.Access != "auto" || b.Host != "" {
		t.Fatalf("bot = %+v", b)
	}
	dir := botstore.BotDir(h.state, b.ID)
	soul, err := os.ReadFile(filepath.Join(dir, "SOUL.md"))
	if first, _, _ := strings.Cut(string(soul), "\n\n"); err != nil || first != job {
		t.Fatalf("SOUL.md = %q, %v", soul, err)
	}
	if memory, err := os.ReadFile(filepath.Join(dir, "MEMORY.md")); err != nil || len(memory) != 0 {
		t.Fatalf("MEMORY.md = %q, %v", memory, err)
	}
	// The pushed bot.list may land before or after the ack (the feed runs on its own); the feed's own test
	// (TestAnOwnerSpeakingBotsV2GetsBotsAndGroupsOnHelloAndAgainAfterAChange) covers the push.
}

func TestBotCreateInAProjectKeepsTheProjectsId(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Tester", "project": h.project, "githubIdentity": "owner", "ackOwnLogin": true}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	if b := h.bot("Tester"); b.Project == "" || b.GitHubIdentity != botstore.IdentityOwner {
		t.Fatalf("bot = %+v", b)
	}
}

func TestBotCreateWithAnEmptyProjectsListIgnoresTheLegacyProject(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Loose", "project": "/not/listed", "projects": []string{}}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	if b := h.bot("Loose"); b.Project != "" || len(b.Projects) != 0 {
		t.Fatalf("bot = %+v", b)
	}
}

func TestBotCreateWithATakenNameOrAnUnknownProjectIsRefusedWithItsCode(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout"})
	if m := h.ask("c2", map[string]any{"type": "bot.create", "name": "scout"}); m["type"] != "error" || m["code"] != proto.CodeBotExists {
		t.Fatalf("a taken name = %v", m)
	}
	if m := h.ask("c3", map[string]any{"type": "bot.create", "name": "Ranger", "project": "/not/listed"}); m["type"] != "error" || m["code"] != proto.CodeUnknownProject {
		t.Fatalf("an unknown project = %v", m)
	}
	if _, err := h.store.BotByName("Ranger"); err == nil {
		t.Fatal("a refused create left a bot")
	}
}

func TestBotUpdateChangesOnlyWhatThePatchNames(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout", "project": h.project, "avatar": "fox"})
	b := h.bot("Scout")
	patch := map[string]any{"name": "Ranger", "model": "opus", "tools": []string{"Read", "Grep"}, "paused": true, "project": ""}
	if m := h.ask("u1", map[string]any{"type": "bot.update", "botId": b.ID, "patch": patch}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	got, err := h.store.Bot(b.ID)
	if err != nil || got.Name != "Ranger" || got.Model != "opus" || !got.Paused || got.Project != "" || got.Avatar != "fox" ||
		strings.Join(got.Tools, ",") != "Read,Grep" {
		t.Fatalf("bot = %+v, %v", got, err)
	}
	if m := h.ask("u2", map[string]any{"type": "bot.update", "botId": b.ID, "patch": map[string]any{"allTools": true}}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	if got, _ := h.store.Bot(b.ID); got.Tools != nil {
		t.Fatalf("allTools left %v, want every tool", got.Tools)
	}
}

func TestBotUpdateAndDeleteOfABotThatIsGoneAreUnknownBot(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("u1", map[string]any{"type": "bot.update", "botId": "bot_gone", "patch": map[string]any{"name": "X"}}); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("update = %v", m)
	}
	if m := h.ask("d1", map[string]any{"type": "bot.delete", "botId": "bot_gone"}); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("delete = %v", m)
	}
}

func TestBotDeleteMovesTheBotsFolderToTheTrash(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "SEO watcher"})
	b := h.bot("SEO watcher")
	if m := h.ask("d1", map[string]any{"type": "bot.delete", "botId": b.ID}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	h.mu.Lock()
	trashed := append([]string(nil), h.trashed...)
	h.mu.Unlock()
	if len(trashed) != 1 || trashed[0] != botstore.BotDir(h.state, b.ID) {
		t.Fatalf("trashed = %v", trashed)
	}
	if _, err := h.store.Bot(b.ID); err == nil {
		t.Fatal("the bot is still there")
	}
}

func TestBotOpenOfABotThatIsGoneIsUnknownBot(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("o1", map[string]any{"type": "bot.open", "botId": "bot_gone"}); m["type"] != "error" || m["code"] != proto.CodeUnknownBot {
		t.Fatalf("reply = %v", m)
	}
}

func TestBotFileReadGivesTheSoulWithItsRevision(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout", "job": "Find broken links."})
	b := h.bot("Scout")
	m := h.ask("r1", map[string]any{"type": "bot.file.read", "botId": b.ID, "path": "SOUL.md"})
	soul := string(botstore.StarterSoul("Find broken links."))
	if m["type"] != "bot.file" || m["botId"] != b.ID || m["path"] != "SOUL.md" || m["content"] != soul || m["revision"] != botstore.Revision([]byte(soul)) {
		t.Fatalf("reply = %v", m)
	}
}

func TestBotFileWriteOnTheRevisionItReadLandsAndAStaleOneIsRefusedWithTheRevisionNow(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout"})
	b := h.bot("Scout")
	read := h.ask("r1", map[string]any{"type": "bot.file.read", "botId": b.ID, "path": "SOUL.md"})
	wrote := h.ask("w1", map[string]any{"type": "bot.file.write", "botId": b.ID, "path": "SOUL.md", "content": "I find broken links.", "baseRevision": read["revision"]})
	if wrote["type"] != "bot.file" || wrote["content"] != "I find broken links." || wrote["revision"] != botstore.Revision([]byte("I find broken links.")) {
		t.Fatalf("write = %v", wrote)
	}
	stale := h.ask("w2", map[string]any{"type": "bot.file.write", "botId": b.ID, "path": "SOUL.md", "content": "mine", "baseRevision": read["revision"]})
	if stale["type"] != "error" || stale["code"] != proto.CodeStaleFile || stale["detail"] != wrote["revision"] {
		t.Fatalf("stale write = %v", stale)
	}
	if body, _ := os.ReadFile(filepath.Join(botstore.BotDir(h.state, b.ID), "SOUL.md")); string(body) != "I find broken links." {
		t.Fatalf("a stale write changed SOUL.md to %q", body)
	}
	kept := h.ask("w3", map[string]any{"type": "bot.file.write", "botId": b.ID, "path": "SOUL.md", "content": "mine", "baseRevision": stale["detail"]})
	if kept["type"] != "bot.file" || kept["content"] != "mine" {
		t.Fatalf("keep mine = %v", kept)
	}
}

func TestBotFileOutsideTheBotsFilesOrOfABotThatIsGoneIsRefused(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout"})
	b := h.bot("Scout")
	if m := h.ask("r1", map[string]any{"type": "bot.file.read", "botId": b.ID, "path": "../../pocketd.db"}); m["type"] != "error" || m["code"] != nil {
		t.Fatalf("a path out of the folder = %v", m)
	}
	if m := h.ask("w1", map[string]any{"type": "bot.file.write", "botId": b.ID, "path": "skills/seo/SKILL.md", "content": "x", "baseRevision": ""}); m["type"] != "error" {
		t.Fatalf("a skill written by a client = %v", m)
	}
	if m := h.ask("r2", map[string]any{"type": "bot.file.read", "botId": "bot_gone", "path": "SOUL.md"}); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("a bot that is gone = %v", m)
	}
}

// Deleting a bot forgets its connector secrets: its rows cascade, the keyring does not.
func TestBotDeleteForgetsTheBotsConnectorSecrets(t *testing.T) {
	h, keys := withSecrets(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "SEO watcher"})
	id := h.bot("SEO watcher").ID
	if m := h.ask("s1", map[string]any{"type": "bot.connector.set", "botId": id, "name": "linear",
		"config":  map[string]any{"type": "http", "url": "https://mcp.linear.app/mcp", "headers": map[string]any{"Authorization": "{{secret:TOKEN}}"}},
		"secrets": map[string]any{"TOKEN": "Bearer lin_123"}}); m["type"] != "ack" {
		t.Fatalf("bot.connector.set = %v", m)
	}
	if len(keys) != 1 {
		t.Fatalf("secrets before = %v", keys)
	}
	if m := h.ask("d1", map[string]any{"type": "bot.delete", "botId": id}); m["type"] != "ack" {
		t.Fatalf("bot.delete = %v", m)
	}
	if len(keys) != 0 {
		t.Fatalf("secrets left after the delete = %v", keys)
	}
}

// A bot.delete that is refused (its folder can't go to the Trash) keeps the bot's connector secrets.
func TestARefusedBotDeleteKeepsTheBotsConnectorSecrets(t *testing.T) {
	h, keys := withSecrets(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "SEO watcher"})
	b := h.bot("SEO watcher")
	msg := set("linear", linearConfig, map[string]string{"TOKEN": "sk-test-123"})
	msg["botId"] = b.ID
	if m := h.ask("s1", msg); m["type"] != "ack" {
		t.Fatalf("set = %v", m)
	}
	dir := h.store.Dir(b.ID) // a folder that can't be emptied, as the Trash refuses one on another filesystem
	if err := os.Chmod(dir, 0o500); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(dir, 0o700) })
	if m := h.ask("d1", map[string]any{"type": "bot.delete", "botId": b.ID}); m["type"] != "error" {
		t.Fatalf("bot.delete = %v, want it refused", m)
	}
	if _, err := h.store.Bot(b.ID); err != nil {
		t.Fatal(err)
	}
	if len(keys) != 1 {
		t.Fatalf("the refused delete forgot the bot's secrets: %d left, want 1", len(keys))
	}
}

// The bots told of a deleted bot's leaving are the other members of every group it was in, each once.
func TestADeletedBotsGroupMatesAreTheOtherMembersOfItsGroups(t *testing.T) {
	h := newBotsHost(t)
	for _, name := range []string{"PM", "Dev", "QA", "Alone"} {
		h.ask(name, map[string]any{"type": "bot.create", "name": name})
	}
	pm, dev, qa := h.bot("PM"), h.bot("Dev"), h.bot("QA")
	for i, g := range [][]string{{pm.ID, dev.ID}, {pm.ID, qa.ID, dev.ID}} {
		if _, err := h.store.CreateGroup(botstore.Group{Name: fmt.Sprintf("Crew %d", i), GitHubIdentity: botstore.IdentityApp}, g, int64(i+1)); err != nil {
			t.Fatal(err)
		}
	}
	got, err := groupMates(h.store, pm.ID)
	want := []string{dev.ID, qa.ID}
	slices.Sort(want)
	if err != nil || !slices.Equal(got, want) {
		t.Fatalf("mates = %v, %v; want %v", got, err, want)
	}
	if got, _ := groupMates(h.store, h.bot("Alone").ID); len(got) != 0 {
		t.Fatalf("a bot in no group has mates %v", got)
	}
}

func TestOnlyTheSendersOfARuleThatChangedOrWhoseRecipientWasRenamedHearOfIt(t *testing.T) {
	a := botstore.BotWake{From: "bot_a", About: "tests", AnswerWithinHours: 24, Enabled: true}
	b := botstore.BotWake{From: "bot_b", About: "docs", AnswerWithinHours: 24, Enabled: true}
	off := b
	off.Enabled = false
	bot := func(name string, rules ...botstore.BotWake) botstore.Bot {
		return botstore.Bot{Name: name, BotWakes: rules}
	}
	if got := ruleSenders(bot("CI", a, b), bot("CI", a, off)); !slices.Equal(got, []string{"bot_b"}) {
		t.Fatalf("a rule turned off told %v", got)
	}
	if got := ruleSenders(bot("CI"), bot("CI", b, a)); !slices.Equal(got, []string{"bot_a", "bot_b"}) {
		t.Fatalf("rules added told %v", got)
	}
	if got := ruleSenders(bot("CI", a), bot("CI", a)); len(got) != 0 {
		t.Fatalf("no change told %v", got)
	}
	if got := ruleSenders(bot("CI", a, b), bot("CI Watch", a, b)); !slices.Equal(got, []string{"bot_a", "bot_b"}) {
		t.Fatalf("a rename told %v", got)
	}
}

// A bot's leaving is also news to the senders of its hand-off rules, in a group of its or not.
func TestADeletedBotsLeavingIsToldToItsGroupMatesAndTheSendersOfItsRules(t *testing.T) {
	h := newBotsHost(t)
	for _, name := range []string{"PM", "Dev", "CI Watch", "Alone"} {
		h.ask(name, map[string]any{"type": "bot.create", "name": name})
	}
	pm, dev, ci, alone := h.bot("PM"), h.bot("Dev"), h.bot("CI Watch"), h.bot("Alone")
	if _, err := h.store.CreateGroup(botstore.Group{Name: "Crew", GitHubIdentity: botstore.IdentityApp}, []string{ci.ID, dev.ID}, 1); err != nil {
		t.Fatal(err)
	}
	rules := []botstore.BotWake{{From: pm.ID, About: "tests", AnswerWithinHours: 24, Enabled: true}, {From: alone.ID, About: "docs", AnswerWithinHours: 24}}
	if _, err := h.store.UpdateBot(ci.ID, botstore.BotPatch{BotWakes: &rules}); err != nil {
		t.Fatal(err)
	}
	got, err := deletionAudience(h.store, ci.ID)
	want := []string{dev.ID, pm.ID, alone.ID}
	slices.Sort(want)
	if err != nil || !slices.Equal(got, want) {
		t.Fatalf("told %v, %v; want %v", got, err, want)
	}
}

// A bot moves only to a harness that runs bots, and a move starts its next Home chat there; its workers go only to
// harnesses that run bots too.
func TestBotUpdateSwitchesTheHarnessOnlyToOneThatRunsBots(t *testing.T) {
	switched := make(chan [3]string, 1)
	h := newBotsHost(t, func(s *Server) {
		s.Switched = func(bot, from, to string) { switched <- [3]string{bot, from, to} }
	})
	h.ask("c1", map[string]any{"type": "bot.create", "name": "Scout"})
	id := h.bot("Scout").ID
	if m := h.ask("u1", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"agent": "cursor"}}); m["type"] == "ack" {
		t.Fatalf("a move to cursor = %v", m)
	}
	if m := h.ask("u2", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"workers": []string{"codex", "pi"}}}); m["type"] == "ack" {
		t.Fatalf("workers on pi = %v", m)
	}
	if m := h.ask("u3", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"agent": "codex", "workers": []string{"codex", "claude"}}}); m["type"] != "ack" {
		t.Fatalf("a move to codex = %v", m)
	}
	if got := <-switched; got != [3]string{id, "claude", "codex"} {
		t.Fatalf("switched %v", got)
	}
	if b := h.bot("Scout"); b.Agent != "codex" || !slices.Equal(b.Workers, []string{"codex", "claude"}) {
		t.Fatalf("bot = %+v", b)
	}
	if m := h.ask("u4", map[string]any{"type": "bot.update", "botId": id, "patch": map[string]any{"agent": "codex", "name": "Scout 2"}}); m["type"] != "ack" {
		t.Fatalf("a patch naming the harness it has = %v", m)
	}
	select {
	case got := <-switched:
		t.Fatalf("a patch that keeps the harness switched it: %v", got)
	default:
	}
}

func TestBotCreateTakesTheHarnessItAndItsWorkersRunOn(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("c1", map[string]any{"type": "bot.create", "name": "Reviewer", "agent": "codex", "workers": []string{"codex", "claude"}}); m["type"] != "ack" {
		t.Fatalf("reply = %v", m)
	}
	if b := h.bot("Reviewer"); b.Agent != "codex" || !slices.Equal(b.Workers, []string{"codex", "claude"}) {
		t.Fatalf("bot = %+v", b)
	}
	if m := h.ask("c2", map[string]any{"type": "bot.create", "name": "Other", "agent": "pi"}); m["type"] != "error" {
		t.Fatalf("a harness that runs no bots = %v", m)
	}
}

func TestBotKickoffRetryOfABotThatIsGoneIsUnknownBot(t *testing.T) {
	h := newBotsHost(t)
	if m := h.ask("k1", map[string]any{"type": "bot.kickoff.retry", "botId": "bot_gone"}); m["type"] != "error" || m["code"] != proto.CodeUnknownBot {
		t.Fatalf("reply = %v", m)
	}
}
