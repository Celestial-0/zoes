package statedb

import (
	"database/sql"
	"os"
	"path/filepath"
	"testing"

	"pocketd/internal/design"
	"pocketd/internal/sqlmigrate"
)

// home048 is a home whose pocketd.db the last migration before designs wrote, with a project and what hangs off it.
func home048(t *testing.T) string {
	t.Helper()
	home := t.TempDir()
	os.MkdirAll(filepath.Join(home, "state"), 0o700)
	db, err := sql.Open("sqlite", Path(home)+"?_pragma=foreign_keys(on)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if err := sqlmigrate.Run(db, upTo(t, 48)); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{
		`INSERT INTO meta (key, value) VALUES ('imported_at', '1'), ('board.limit', '6')`,
		`INSERT INTO projects (id, path, position) VALUES ('p1', '/p', 0)`,
		`INSERT INTO locals (id, project_id, name, position) VALUES ('l1', 'p1', 'Local 1', 0)`,
		`INSERT INTO tickets (id, project_id, title, prompt, provider, state, position) VALUES ('t1', 'p1', 'Fix', 'do', 'claude', 'todo', 0)`,
		`INSERT INTO bots (id, name, project_id, created_at, position) VALUES ('bot_1', 'Scout', 'p1', 1, 0)`,
		`INSERT INTO automations (id, project_id, name, prompt, provider, schedule, enabled, position) VALUES ('on', 'p1', 'On', 'x', 'claude', '{}', 1, 0)`,
	} {
		if _, err := db.Exec(q); err != nil {
			t.Fatalf("%s: %v", q, err)
		}
	}
	return home
}

func TestUpgradingFromMigration048KeepsEverythingAndOpensAnEmptyDesignLibrary(t *testing.T) {
	home := home048(t)
	db, err := Open(home)
	if err != nil {
		t.Fatal(err)
	}
	var locals, autos, limit, tickets, bots int
	db.QueryRow(`SELECT COUNT(*) FROM tickets`).Scan(&tickets)
	db.QueryRow(`SELECT COUNT(*) FROM bots`).Scan(&bots)
	db.QueryRow(`SELECT COUNT(*) FROM locals`).Scan(&locals)
	db.QueryRow(`SELECT COUNT(*) FROM automations`).Scan(&autos)
	db.QueryRow(`SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'board.limit'`).Scan(&limit)
	if locals != 1 || autos != 1 || limit != 6 || tickets != 1 || bots != 1 {
		t.Fatalf("after the upgrade: %d locals, %d automations, %d tickets, %d bots, board limit %d", locals, autos, tickets, bots, limit)
	}
	s, err := design.Open(db, "h1")
	if err != nil {
		t.Fatal(err)
	}
	page, err := s.List("")
	if err != nil || page.CatalogVersion != 1 || len(page.Designs) != 0 || len(page.Folders) != 0 {
		t.Fatalf("library %+v %v", page, err)
	}
	r, err := s.Import(design.Import{AgentID: "a1", CallID: "c1", ProjectID: "p1", Title: "Kyoto", HTML: []byte("<p>k</p>")})
	if err != nil {
		t.Fatal(err)
	}
	db.Close()

	db, err = Open(home)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	s, err = design.Open(db, "h1")
	if err != nil {
		t.Fatal(err)
	}
	if d, doc, err := s.Get(r.DesignID); err != nil || string(doc) != "<p>k</p>" || d.ProjectID == nil || *d.ProjectID != "p1" {
		t.Fatalf("after reopening: %+v %q %v", d, doc, err)
	}
}
