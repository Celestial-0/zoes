package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/statedb"
)

// mismatchStore has a PM run (agent a-pm, terminal t-pm, claude 4242) and a Dev run in terminal t-dev.
func mismatchStore(t *testing.T) (*botstore.Store, botstore.Run) {
	t.Helper()
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	s := botstore.Open(db, filepath.Join(home, "state"), os.RemoveAll)
	var runs []botstore.Run
	for i, name := range []string{"PM", "Dev"} {
		b, err := s.CreateBot(botstore.Bot{Name: name, Access: "full"}, []byte("soul"), nil, 1)
		if err != nil {
			t.Fatal(err)
		}
		r, err := s.NewRun(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Approver: botstore.Owner, Access: "full"}, "sid-"+name, 1)
		if err != nil {
			t.Fatal(err)
		}
		if err := s.BindProcess(r.ID, 4242+i, 99); err != nil {
			t.Fatal(err)
		}
		if err := s.Bind(r.ID, "t-"+strings.ToLower(name), "a-"+strings.ToLower(name)); err != nil {
			t.Fatal(err)
		}
		runs = append(runs, r)
	}
	return s, runs[0]
}

// A claude in the Dev's terminal claiming the PM's run raises Needs you on the PM's chain root, naming both runs.
func TestAClaimedRunRaisesNeedsYouOnItsRootNamingWhereTheClaimCameFrom(t *testing.T) {
	s, pm := mismatchStore(t)
	text, root, ok := mismatchNotice(s, pm.ID, "sid-PM", 777, "t-dev")
	if !ok || root != "a-pm" || !strings.Contains(text, pm.ID) || !strings.Contains(text, "Dev") || !strings.Contains(text, "PM") {
		t.Fatalf("%v %q %q", ok, root, text)
	}
}

// A report that matches the record, or names no run pocketd has, raises nothing.
func TestAReportPocketdCantConfirmRaisesNothing(t *testing.T) {
	s, pm := mismatchStore(t)
	if _, _, ok := mismatchNotice(s, pm.ID, "sid-PM", 4242, "t-pm"); ok {
		t.Fatal("a matching report raised Needs you")
	}
	if _, _, ok := mismatchNotice(s, "run_nosuch", "sid-PM", 777, "t-dev"); ok {
		t.Fatal("an unknown run raised Needs you")
	}
}

// A spoofing claude reports on every call; the owner hears once per claimed run and process.
func TestTheOwnerHearsOfAClaimOnce(t *testing.T) {
	s, pm := mismatchStore(t)
	var raised []string
	report := guardMismatch(s, func(agent, text string) { raised = append(raised, agent) })
	dev := peer.Principal{Kind: peer.PTY, Terminal: "t-dev"}
	report(dev, pm.ID, "sid-x", 777)
	report(dev, pm.ID, "sid-x", 777)
	report(dev, pm.ID, "sid-y", 778)
	if len(raised) != 2 || raised[0] != "a-pm" {
		t.Fatalf("raised %q", raised)
	}
}
