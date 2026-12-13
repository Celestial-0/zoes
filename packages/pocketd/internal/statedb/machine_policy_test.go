package statedb

import (
	"database/sql"
	"io/fs"
	"testing"
	"testing/fstest"

	"pocketd/internal/sqlmigrate"
)

func TestUpgradingExistingHostsStartsAtAskAndThisMachineAtNothing(t *testing.T) {
	db, err := sql.Open("sqlite", ":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	previous := fstest.MapFS{}
	files, err := fs.ReadDir(migrations, "migrations")
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range files {
		if f.Name() >= "017_machine_policy.sql" {
			continue
		}
		raw, err := fs.ReadFile(migrations, "migrations/"+f.Name())
		if err != nil {
			t.Fatal(err)
		}
		previous["migrations/"+f.Name()] = &fstest.MapFile{Data: raw}
	}
	if err := sqlmigrate.Run(db, previous); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`INSERT INTO hosts(id,name,target,position) VALUES('vps','User name','{}',0)`); err != nil {
		t.Fatal(err)
	}
	if err := sqlmigrate.Run(db, migrations); err != nil {
		t.Fatal(err)
	}
	for id, want := range map[string]string{"vps": "ask", "": "nothing"} {
		var policy, access string
		if err := db.QueryRow(`SELECT agents_from_others,highest_access FROM machine_policy WHERE machine_id=?`, id).Scan(&policy, &access); err != nil || policy != want || access != "ask" {
			t.Fatalf("%s: %s %s %v", id, policy, access, err)
		}
	}
}
