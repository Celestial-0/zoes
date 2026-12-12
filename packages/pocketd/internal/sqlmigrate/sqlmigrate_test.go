package sqlmigrate

import (
	"database/sql"
	"strings"
	"testing"
	"testing/fstest"

	_ "modernc.org/sqlite"
)

func TestTwoMigrationsWithOneNumberAreRefusedBeforeEitherRuns(t *testing.T) {
	db := open(t)
	fsys := fstest.MapFS{
		"migrations/001_init.sql":    {Data: []byte(`CREATE TABLE a (x INTEGER);`)},
		"migrations/002_bots.sql":    {Data: []byte(`CREATE TABLE b (x INTEGER);`)},
		"migrations/002_tickets.sql": {Data: []byte(`CREATE TABLE c (x INTEGER);`)},
	}
	err := Run(db, fsys)
	if err == nil || !strings.Contains(err.Error(), "share number 2") {
		t.Fatalf("Run = %v, want a shared-number error", err)
	}
	var n int
	db.QueryRow(`SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'a'`).Scan(&n)
	if n != 0 {
		t.Fatal("a migration ran before the shared number was refused")
	}
}

func TestMigrationsAboveTheDatabasesVersionRunInOrder(t *testing.T) {
	db := open(t)
	fsys := fstest.MapFS{
		"migrations/001_init.sql": {Data: []byte(`CREATE TABLE a (x INTEGER);`)},
	}
	if err := Run(db, fsys); err != nil {
		t.Fatal(err)
	}
	fsys["migrations/015_bots.sql"] = &fstest.MapFile{Data: []byte(`CREATE TABLE b (x INTEGER);`)}
	if err := Run(db, fsys); err != nil {
		t.Fatal(err)
	}
	var v int
	db.QueryRow(`SELECT MAX(version) FROM schema_version`).Scan(&v)
	if v != 15 {
		t.Fatalf("version = %d, want 15", v)
	}
}

func open(t *testing.T) *sql.DB {
	t.Helper()
	db, err := sql.Open("sqlite", ":memory:")
	if err != nil {
		t.Fatal(err)
	}
	db.SetMaxOpenConns(1)
	t.Cleanup(func() { db.Close() })
	return db
}
