package design

import (
	"strings"
	"testing"
)

func (e *env) access(agent, project string) Access { return Access{AgentID: agent, ProjectID: project} }

func TestAnAgentReadsTheDesignItsOnlyOriginPointsAt(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	e.reopen()
	d, doc, err := e.s.AgentGet(e.access("a1", "p1"))
	if err != nil {
		t.Fatal(err)
	}
	if d.ID != r.DesignID || d.ContentRev != 1 || string(doc) != "<h1>Kyoto</h1>" {
		t.Fatalf("got %+v %q", d, doc)
	}
}

func TestAnExplicitBindingBeatsOriginsAndSurvivesRestart(t *testing.T) {
	e := newEnv(t)
	first := e.import1("a1", "call_1", "p1", "One", "<p>1</p>")
	second := e.import1("a1", "call_2", "p1", "Two", "<p>2</p>")
	if _, _, err := e.s.AgentGet(e.access("a1", "p1")); err == nil || !strings.Contains(err.Error(), "several") {
		t.Fatalf("two origins read as %v, want an ambiguity", err)
	}
	if _, err := e.s.Bind(e.access("a1", "p1"), second.DesignID); err != nil {
		t.Fatal(err)
	}
	e.reopen()
	d, _, err := e.s.AgentGet(e.access("a1", "p1"))
	if err != nil || d.ID != second.DesignID {
		t.Fatalf("got %+v, %v; want %s not %s", d, err, second.DesignID, first.DesignID)
	}
}

func TestAnAgentWithNothingBoundReadsNothing(t *testing.T) {
	e := newEnv(t)
	e.import1("someone-else", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	_, _, err := e.s.AgentGet(e.access("a1", "p1"))
	is(t, err, ErrNotBound)
}

func TestAProjectsAgentCannotBindOrReachAnotherProjectsDesign(t *testing.T) {
	e := newEnv(t)
	other := e.import1("a2", "call_1", "p2", "Other", "<p>other</p>")
	_, err := e.s.Bind(e.access("a1", "p1"), other.DesignID)
	is(t, err, ErrForbidden)

	// A binding written while the design was in p1 stops working once the design is not in the caller's project.
	own := e.import1("a1", "call_2", "p1", "Own", "<p>own</p>")
	if _, err := e.s.Bind(e.access("a1", "p1"), own.DesignID); err != nil {
		t.Fatal(err)
	}
	if _, _, err := e.s.AgentGet(e.access("a1", "p2")); err == nil {
		t.Fatal("an agent whose folder moved to another project still read its old design")
	}
}

func TestFolderMembershipGrantsAnAgentNothing(t *testing.T) {
	e := newEnv(t)
	mine := e.import1("a1", "call_1", "p1", "Mine", "<p>mine</p>")
	theirs := e.import1("a2", "call_2", "p2", "Theirs", "<p>theirs</p>")
	e.folder("Shared", mine.DesignID, theirs.DesignID)
	d, _, err := e.s.AgentGet(e.access("a1", "p1"))
	if err != nil || d.ID != mine.DesignID {
		t.Fatalf("got %+v, %v", d, err)
	}
	if _, err := e.s.AgentSave(e.access("a1", "p1"), mine.DesignID, 1, []byte("<p>x</p>")); err != nil {
		t.Fatal(err)
	}
	if rev := e.summary(theirs.DesignID).ContentRev; rev != 1 {
		t.Fatalf("the other project's design moved to revision %d", rev)
	}
}

func TestADesignWhoseProjectWasRemovedIsClosedToItsAgent(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	if _, err := e.db.Exec(`DELETE FROM projects WHERE id = 'p1'`); err != nil {
		t.Fatal(err)
	}
	_, _, err := e.s.AgentGet(e.access("a1", "p1"))
	is(t, err, ErrForbidden)
	_, err = e.s.AgentSave(e.access("a1", "p1"), r.DesignID, 1, []byte("<p>x</p>"))
	is(t, err, ErrForbidden)
}

func TestADesignFromAnotherHostIsClosedToAgents(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	if _, err := e.db.Exec(`UPDATE designs SET origin_host_id = 'h2' WHERE id = ?`, r.DesignID); err != nil {
		t.Fatal(err)
	}
	_, _, err := e.s.AgentGet(e.access("a1", "p1"))
	is(t, err, ErrForbidden)
}

func TestAnAgentSavesAgainstTheRevisionItReadAndAStaleOneConflicts(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	events, cancel := e.s.Subscribe()
	defer cancel()
	saved, err := e.s.AgentSave(e.access("a1", "p1"), r.DesignID, 1, []byte("<h1>Kyoto 2</h1>"))
	if err != nil || saved.ContentRev != 2 || saved.DesignID != r.DesignID {
		t.Fatalf("got %+v, %v", saved, err)
	}
	if ev := <-events; ev.DesignID != r.DesignID || ev.ContentRev != 2 {
		t.Fatalf("event %+v", ev)
	}
	_, err = e.s.AgentSave(e.access("a1", "p1"), r.DesignID, 1, []byte("<h1>Kyoto 3</h1>"))
	is(t, err, ErrConflict)
	if got := e.revisions(r.DesignID); len(got) != 2 || got[1] != "2/1/agent/a1/"+hostID+"/body" {
		t.Fatalf("revisions %v", got)
	}
}

func TestAnAgentCreatesADesignInItsProjectAndIsBoundToIt(t *testing.T) {
	e := newEnv(t)
	r, err := e.s.AgentCreate(e.access("a1", "p1"), "  Orbit ", []byte("<p>orbit</p>"))
	if err != nil || r.ContentRev != 1 {
		t.Fatalf("got %+v, %v", r, err)
	}
	e.reopen()
	d, doc, err := e.s.AgentGet(e.access("a1", "p1"))
	if err != nil || d.ID != r.DesignID || d.Title != "Orbit" || string(doc) != "<p>orbit</p>" || d.ProjectID == nil || *d.ProjectID != "p1" || d.OriginHostID != hostID {
		t.Fatalf("got %+v %q, %v", d, doc, err)
	}
	if got := e.revisions(r.DesignID); len(got) != 1 || got[0] != "1/0/agent/a1/"+hostID+"/body" {
		t.Fatalf("revisions %v", got)
	}
}

func TestAnAgentThatHasADesignCannotCreateASecondByRetrying(t *testing.T) {
	e := newEnv(t)
	if _, err := e.s.AgentCreate(e.access("a1", "p1"), "Orbit", []byte("<p>orbit</p>")); err != nil {
		t.Fatal(err)
	}
	_, err := e.s.AgentCreate(e.access("a1", "p1"), "Orbit", []byte("<p>orbit</p>"))
	is(t, err, ErrAlreadyBound)
	if n := len(e.list()); n != 1 {
		t.Fatalf("%d designs", n)
	}
}

func TestAnAgentCannotCreateInAProjectThatIsGone(t *testing.T) {
	e := newEnv(t)
	_, err := e.s.AgentCreate(e.access("a1", "nope"), "Orbit", []byte("<p>orbit</p>"))
	is(t, err, ErrNoProject)
	_, err = e.s.AgentCreate(e.access("a1", ""), "Orbit", []byte("<p>orbit</p>"))
	is(t, err, ErrInvalid)
}

func (e *env) list() []Summary {
	e.t.Helper()
	p, err := e.s.List("")
	if err != nil {
		e.t.Fatal(err)
	}
	return p.Designs
}
