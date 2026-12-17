package statedb

import (
	"database/sql"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"strconv"
	"strings"
	"testing"
	"testing/fstest"

	"pocketd/internal/sqlmigrate"
)

// upTo is the migrations numbered n or less: the schema of an older pocketd.
func upTo(t *testing.T, n int) fs.FS {
	t.Helper()
	out := fstest.MapFS{}
	names, err := fs.Glob(migrations, "migrations/*.sql")
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range names {
		v, err := strconv.Atoi(strings.SplitN(path.Base(name), "_", 2)[0])
		if err != nil {
			t.Fatal(err)
		}
		if v <= n {
			b, _ := fs.ReadFile(migrations, name)
			out[name] = &fstest.MapFile{Data: b}
		}
	}
	return out
}

// home0181 is a home whose pocketd.db a 0.1.81 pocketd wrote: a project, a Team in it, and two automations.
func home0181(t *testing.T) string {
	t.Helper()
	home := t.TempDir()
	os.MkdirAll(filepath.Join(home, "state"), 0o700)
	db, err := sql.Open("sqlite", Path(home)+"?_pragma=foreign_keys(on)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if err := sqlmigrate.Run(db, upTo(t, 8)); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{
		`INSERT INTO meta (key, value) VALUES ('imported_at', '1')`,
		`INSERT INTO projects (id, path, position) VALUES ('p1', '/p', 0)`,
		`INSERT INTO teams (id, project_id, kind, pm, terminal, created_at, position) VALUES ('team-a', 'p1', 'software-house', 'agent-1', 'term-1', 3, 0)`,
		`INSERT INTO automations (id, project_id, name, prompt, provider, schedule, enabled, position) VALUES ('on', 'p1', 'On', 'x', 'claude', '{}', 1, 0), ('off', 'p1', 'Off', 'x', 'claude', '{}', 0, 1)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	return home
}

// A 0.1.81 Team becomes a group named Team with the same id, project, session and teams/ folder.
func TestA0181TeamBecomesASoftwareHouseGroup(t *testing.T) {
	db, err := Open(home0181(t))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	var id, name, project, template, identity, folder, pm, terminal string
	var created int64
	if err := db.QueryRow(`SELECT id, name, project_id, template, github_identity, folder, pm, terminal, created_at FROM bot_groups`).
		Scan(&id, &name, &project, &template, &identity, &folder, &pm, &terminal, &created); err != nil {
		t.Fatal(err)
	}
	got := []any{id, name, project, template, identity, folder, pm, terminal, created}
	want := []any{"team-a", "Team", "p1", "software-house", "app", "teams/team-a", "agent-1", "term-1", int64(3)}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("%v, want %v", got, want)
	}
	// The teams table stays for a rollback: a pocketd put back to main reads it at start.
	var teams int
	db.QueryRow(`SELECT COUNT(*) FROM teams`).Scan(&teams)
	if teams != 1 {
		t.Fatalf("%d teams left for a rollback, want 1", teams)
	}
}

// An automation turned on before the bots migration (015) counts as turned on by the owner; one that was off has nobody.
func TestAnAutomationOnBeforeTheBotsMigrationWasTurnedOnByTheOwner(t *testing.T) {
	db, err := Open(home0181(t))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	rows, err := db.Query(`SELECT id, bot_id, created_by_bot, enabled_by, enabled_at FROM automations ORDER BY position`)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	var got []string
	for rows.Next() {
		var id, bot, by, enabledBy string
		var at int64
		rows.Scan(&id, &bot, &by, &enabledBy, &at)
		got = append(got, strings.Join([]string{id, bot, by, enabledBy, strconv.FormatInt(at, 10)}, "|"))
	}
	if want := []string{"on|||owner|0", "off||||0"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("%q, want %q", got, want)
	}
}

// The new tables take a bot, a group of it and a run, and refuse a second bot of the same name in any case.
func TestTheBotTablesTakeABotAGroupAndARunAndRefuseADuplicateName(t *testing.T) {
	db, err := Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	for _, q := range []string{
		`INSERT INTO bots (id, name, created_at, position) VALUES ('bot_a', 'PM', 1, 0)`,
		`INSERT INTO bot_groups (id, name, folder, created_at, position) VALUES ('grp_a', 'G', 'groups/grp_a', 1, 0)`,
		`INSERT INTO group_members (group_id, bot_id, position) VALUES ('grp_a', 'bot_a', 0)`,
		`INSERT INTO bot_runs (id, bot_id, kind, chain_root, identity, effective_mode, approver, session_id, created_at) VALUES ('run_a', 'bot_a', 'chat', 'run_a', 'app', 'ask', 'owner', 'sid', 1)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	if _, err := db.Exec(`INSERT INTO bots (id, name, created_at, position) VALUES ('bot_b', 'pm', 1, 1)`); err == nil {
		t.Fatal("two bots named PM")
	}
	var access string
	var first int
	db.QueryRow(`SELECT access, first_run FROM bots WHERE id = 'bot_a'`).Scan(&access, &first)
	if access != "ask" || first != 1 {
		t.Fatalf("a new bot: access %q, first_run %d", access, first)
	}
}

func TestThePhase1TablesTakeADraftASkillAConnectorAndATemplateAndGoWithTheirBot(t *testing.T) {
	db, err := Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	for _, q := range []string{
		`INSERT INTO bots (id, name, created_at, position) VALUES ('bot_a', 'Scout', 1, 0)`,
		`INSERT INTO bot_drafts (id, proposer_bot, kind, body, why, created_at, expires_at) VALUES ('drf_a', 'bot_a', 'skill', '{"name":"seo","body":"x"}', 'asked twice', 1, 1209600001)`,
		`INSERT INTO bot_skills (bot_id, name, sha256, approved_at) VALUES ('bot_a', 'seo', 'abc', 2)`,
		`INSERT INTO bot_connectors (bot_id, name, config, position) VALUES ('bot_a', 'linear', '{"type":"http","url":"https://mcp.linear.app/mcp"}', 0)`,
		`INSERT INTO templates (id, source, path, name, created_at) VALUES ('tpl_a', 'user', 'templates/tpl_a', 'SEO desk', 3)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	var status, result string
	var closed int64
	if err := db.QueryRow(`SELECT status, result, closed_at FROM bot_drafts WHERE id = 'drf_a'`).Scan(&status, &result, &closed); err != nil {
		t.Fatal(err)
	}
	if status != "open" || result != "{}" || closed != 0 {
		t.Fatalf("a new draft: status %q, result %q, closed_at %d", status, result, closed)
	}
	for _, q := range []string{
		`INSERT INTO bot_drafts (id, proposer_bot, kind, body, created_at, expires_at) VALUES ('drf_b', 'bot_a', 'team', '{}', 1, 2)`,
		`INSERT INTO bot_drafts (id, proposer_bot, kind, body, status, created_at, expires_at) VALUES ('drf_c', 'bot_a', 'bot', '{}', 'done', 1, 2)`,
		`INSERT INTO bot_drafts (id, proposer_bot, kind, body, created_at, expires_at) VALUES ('drf_d', NULL, 'bot', '{}', 1, 2)`,
	} {
		if _, err := db.Exec(q); err == nil {
			t.Fatalf("a draft of an unknown kind or status, or with no proposer, was stored: %s", q)
		}
	}
	if _, err := db.Exec(`INSERT INTO bot_skills (bot_id, name, sha256, approved_at) VALUES ('bot_a', 'seo', 'def', 3)`); err == nil {
		t.Fatal("a bot approved two skills of one name")
	}
	if _, err := db.Exec(`INSERT INTO bot_skills (bot_id, name, sha256, approved_at) VALUES ('bot_gone', 'seo', 'abc', 3)`); err == nil {
		t.Fatal("a skill was approved for a bot that does not exist")
	}
	if _, err := db.Exec(`DELETE FROM bots WHERE id = 'bot_a'`); err != nil {
		t.Fatal(err)
	}
	for _, table := range []string{"bot_drafts", "bot_skills", "bot_connectors"} {
		var n int
		db.QueryRow(`SELECT count(*) FROM ` + table).Scan(&n)
		if n != 0 {
			t.Errorf("%s kept %d rows of a deleted bot", table, n)
		}
	}
	var templates int
	db.QueryRow(`SELECT count(*) FROM templates`).Scan(&templates)
	if templates != 1 {
		t.Fatalf("templates = %d, want the one saved (a template outlives the group and bots it came from)", templates)
	}
}

// Migration 024 on a database whose group has a lead and whose bot proposed a group keeps the group, its members and
// its PM session, drops the lead column, and deletes the group draft but not a bot draft.
func TestMigration024KeepsTheGroupAndDropsItsLeadAndTheGroupDrafts(t *testing.T) {
	home := t.TempDir()
	os.MkdirAll(filepath.Join(home, "state"), 0o700)
	db, err := sql.Open("sqlite", Path(home)+"?_pragma=foreign_keys(on)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if err := sqlmigrate.Run(db, upTo(t, 23)); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{
		`INSERT INTO bots (id, name, created_at, position) VALUES ('bot_a', 'PM', 1, 0), ('bot_b', 'QA', 1, 1)`,
		`INSERT INTO bot_groups (id, name, folder, lead_bot, pm, terminal, created_at, position) VALUES ('grp_a', 'House', 'groups/grp_a', 'bot_a', 'agent-1', 'term-1', 1, 0)`,
		`INSERT INTO group_members (group_id, bot_id, position) VALUES ('grp_a', 'bot_a', 0), ('grp_a', 'bot_b', 1)`,
		`INSERT INTO bot_drafts (id, proposer_bot, kind, body, created_at, expires_at) VALUES ('drf_g', 'bot_a', 'group', '{}', 1, 2), ('drf_b', 'bot_a', 'bot', '{}', 1, 2)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	if err := sqlmigrate.Run(db, migrations); err != nil {
		t.Fatal(err)
	}
	var name, pm, terminal string
	if err := db.QueryRow(`SELECT name, pm, terminal FROM bot_groups WHERE id = 'grp_a'`).Scan(&name, &pm, &terminal); err != nil || name != "House" || pm != "agent-1" || terminal != "term-1" {
		t.Fatalf("group = %q %q %q, %v", name, pm, terminal, err)
	}
	var members, leads int
	db.QueryRow(`SELECT COUNT(*) FROM group_members WHERE group_id = 'grp_a'`).Scan(&members)
	db.QueryRow(`SELECT COUNT(*) FROM pragma_table_info('bot_groups') WHERE name = 'lead_bot'`).Scan(&leads)
	if members != 2 || leads != 0 {
		t.Fatalf("members %d, lead columns %d; want 2 and 0", members, leads)
	}
	var drafts []string
	rows, err := db.Query(`SELECT id FROM bot_drafts ORDER BY id`)
	if err != nil {
		t.Fatal(err)
	}
	for rows.Next() {
		var id string
		rows.Scan(&id)
		drafts = append(drafts, id)
	}
	rows.Close()
	if !reflect.DeepEqual(drafts, []string{"drf_b"}) {
		t.Fatalf("drafts = %v, want only the bot draft", drafts)
	}
	if _, err := db.Exec(`DELETE FROM bot_groups WHERE id = 'grp_a'`); err != nil {
		t.Fatal(err)
	}
	if db.QueryRow(`SELECT COUNT(*) FROM group_members`).Scan(&members); members != 0 {
		t.Fatalf("members %d after the group went; want the cascade kept", members)
	}
}

// Groups became folders: a bot an older pocketd put in two groups stays in the one listed first.
func TestABotInTwoGroupsKeepsTheFirst(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "pocketd.db")+"?_pragma=foreign_keys(on)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if err := sqlmigrate.Run(db, upTo(t, 33)); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{
		`INSERT INTO bots (id, name, created_at, position) VALUES ('a', 'A', 1, 0), ('b', 'B', 1, 1)`,
		`INSERT INTO bot_groups (id, name, github_identity, folder, created_at, position) VALUES ('later', 'Later', 'app', 'groups/later', 1, 1), ('first', 'First', 'app', 'groups/first', 1, 0)`,
		`INSERT INTO group_members (group_id, bot_id, position) VALUES ('later', 'a', 0), ('first', 'a', 0), ('later', 'b', 1)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	if err := sqlmigrate.Run(db, upTo(t, 34)); err != nil {
		t.Fatal(err)
	}
	var got string
	if err := db.QueryRow(`SELECT group_concat(bot_id || ':' || group_id, ' ' ORDER BY bot_id) FROM group_members`).Scan(&got); err != nil {
		t.Fatal(err)
	}
	if got != "a:first b:later" {
		t.Fatalf("members = %q", got)
	}
}

func TestMigration039GivesEachBotItsProjectAsItsFirstAndAsksBeforeNewWork(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "pocketd.db")+"?_pragma=foreign_keys(on)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if err := sqlmigrate.Run(db, upTo(t, 38)); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{
		`INSERT INTO projects (id, path, position) VALUES ('p1', '/p', 0)`,
		`INSERT INTO bots (id, name, project_id, created_at, position) VALUES ('a', 'A', 'p1', 1, 0), ('b', 'B', NULL, 1, 1)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	if err := sqlmigrate.Run(db, migrations); err != nil {
		t.Fatal(err)
	}
	var got string
	if err := db.QueryRow(`SELECT group_concat(bot_id || ':' || project_id || ':' || position, ' ') FROM bot_projects`).Scan(&got); err != nil || got != "a:p1:0" {
		t.Fatalf("bot_projects = %q, %v", got, err)
	}
	var newWork, keepTo string
	var pinned sql.NullInt64
	if err := db.QueryRow(`SELECT new_work, keep_to, pinned_at FROM bots WHERE id = 'b'`).Scan(&newWork, &keepTo, &pinned); err != nil || newWork != "ask" || keepTo != "[]" || pinned.Valid {
		t.Fatalf("b = %q %q %v, %v", newWork, keepTo, pinned, err)
	}
}
