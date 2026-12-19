package design

import (
	"bytes"
	"database/sql"
	"errors"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

const hostID = "h1"

type env struct {
	t    *testing.T
	path string
	db   *sql.DB
	s    *Store
}

func newEnv(t *testing.T) *env {
	t.Helper()
	e := &env{t: t, path: filepath.Join(t.TempDir(), "pocketd.db")}
	e.db = dbtest.Open(t, e.path)
	for _, id := range []string{"p1", "p2"} {
		if _, err := e.db.Exec(`INSERT INTO projects (id, path, position) VALUES (?, ?, 0)`, id, "/"+id); err != nil {
			t.Fatal(err)
		}
	}
	e.open()
	return e
}

func (e *env) open() {
	e.t.Helper()
	s, err := Open(e.db, hostID)
	if err != nil {
		e.t.Fatal(err)
	}
	e.s = s
}

// reopen closes the database and opens the file again, so what follows reads only what was committed.
func (e *env) reopen() {
	e.t.Helper()
	if err := e.db.Close(); err != nil {
		e.t.Fatal(err)
	}
	e.db = dbtest.Open(e.t, e.path)
	e.open()
}

func (e *env) import1(agent, call, project, title, html string) Result {
	e.t.Helper()
	r, err := e.s.Import(Import{AgentID: agent, CallID: call, ProjectID: project, Title: title, HTML: []byte(html)})
	if err != nil {
		e.t.Fatalf("import %s/%s: %v", agent, call, err)
	}
	return r
}

func (e *env) folder(name string, ids ...string) Result {
	e.t.Helper()
	r, err := e.s.CreateFolder(e.s.newID(), name, e.version(), ids)
	if err != nil {
		e.t.Fatalf("create folder %q: %v", name, err)
	}
	return r
}

func (e *env) version() int64 {
	e.t.Helper()
	p, err := e.s.List("")
	if err != nil {
		e.t.Fatal(err)
	}
	return p.CatalogVersion
}

func (e *env) summary(id string) Summary {
	e.t.Helper()
	d, _, err := e.s.Get(id)
	if err != nil {
		e.t.Fatal(err)
	}
	return d
}

func (e *env) revisions(id string) (rows []string) {
	e.t.Helper()
	q, err := e.db.Query(`SELECT rev, COALESCE(parent_rev, 0), author_kind, author_ref, host_id, html IS NOT NULL FROM design_revisions WHERE design_id = ? ORDER BY rev`, id)
	if err != nil {
		e.t.Fatal(err)
	}
	defer q.Close()
	for q.Next() {
		var rev, parent int
		var kind, ref, host string
		var body bool
		if err := q.Scan(&rev, &parent, &kind, &ref, &host, &body); err != nil {
			e.t.Fatal(err)
		}
		rows = append(rows, strings.Join([]string{strconv.Itoa(rev), strconv.Itoa(parent), kind, ref, host, map[bool]string{true: "body", false: "pruned"}[body]}, "/"))
	}
	return rows
}

func is(t *testing.T, err, want error) {
	t.Helper()
	if !errors.Is(err, want) {
		t.Fatalf("error %v, want %v", err, want)
	}
}

func TestAnImportedPageIsAReadableDesignInItsProject(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	e.reopen()
	d, doc, err := e.s.Get(r.DesignID)
	if err != nil {
		t.Fatal(err)
	}
	if string(doc) != "<h1>Kyoto</h1>" || d.Title != "Kyoto" || d.ContentRev != 1 || d.OriginHostID != hostID || d.FolderID != nil || d.ProjectID == nil || *d.ProjectID != "p1" {
		t.Fatalf("got %+v %q", d, doc)
	}
}

func TestImportingTheSameCallTwiceReturnsTheSameDesign(t *testing.T) {
	e := newEnv(t)
	first := e.import1("a1", "call_1", "p1", "Kyoto", "<h1>Kyoto</h1>")
	e.reopen()
	again, err := e.s.Import(Import{AgentID: "a1", CallID: "call_1", ProjectID: "p1", Title: "Other", HTML: []byte("<p>other</p>")})
	if err != nil {
		t.Fatal(err)
	}
	if again.DesignID != first.DesignID || again.CatalogVersion != first.CatalogVersion {
		t.Fatalf("second import %+v, first %+v", again, first)
	}
	if got, ok, _ := e.s.ByOrigin("a1", "call_1"); !ok || got.DesignID != first.DesignID {
		t.Fatalf("by origin: %+v %v", got, ok)
	}
	other := e.import1("a1", "call_2", "p1", "Kyoto", "<h1>Kyoto</h1>")
	if other.DesignID == first.DesignID {
		t.Fatal("two calls with identical bytes collapsed into one design")
	}
}

func TestAnImportWithoutALiveProjectIsRefused(t *testing.T) {
	e := newEnv(t)
	_, err := e.s.Import(Import{AgentID: "a1", CallID: "c", ProjectID: "gone", Title: "x", HTML: []byte("<p>")})
	is(t, err, ErrNoProject)
	if p, _ := e.s.List(""); len(p.Designs) != 0 {
		t.Fatal("a refused import left a design")
	}
}

func TestADocumentOverTheBudgetIsRefusedAndTheLimitItselfIsKept(t *testing.T) {
	e := newEnv(t)
	_, err := e.s.Import(Import{AgentID: "a1", CallID: "big", ProjectID: "p1", Title: "x", HTML: bytes.Repeat([]byte("a"), proto.MaxDesignDocument+1)})
	is(t, err, ErrTooLarge)
	r := e.import1("a1", "edge", "p1", "x", strings.Repeat("a", proto.MaxDesignDocument))
	_, err = e.s.Save(r.DesignID, 1, bytes.Repeat([]byte("a"), proto.MaxDesignDocument+1), Author{"user", "d1"})
	is(t, err, ErrTooLarge)
	if _, err := e.s.Save(r.DesignID, 1, bytes.Repeat([]byte("b"), proto.MaxDesignDocument), Author{"user", "d1"}); err != nil {
		t.Fatal(err)
	}
}

func TestASaveAppendsOneRevisionChainedToItsParentWithItsAuthor(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "c1", "p1", "Kyoto", "<p>1</p>")
	s2, err := e.s.Save(r.DesignID, 1, []byte("<p>2</p>"), Author{"user", "dev-1"})
	if err != nil {
		t.Fatal(err)
	}
	s3, err := e.s.Save(r.DesignID, 2, []byte("<p>3</p>"), Author{"agent", "a9"})
	if err != nil {
		t.Fatal(err)
	}
	if s2.ContentRev != 2 || s3.ContentRev != 3 || s3.CatalogVersion <= s2.CatalogVersion {
		t.Fatalf("results %+v %+v", s2, s3)
	}
	e.reopen()
	want := []string{"1/0/agent/a1/h1/body", "2/1/user/dev-1/h1/body", "3/2/agent/a9/h1/body"}
	if got := e.revisions(r.DesignID); strings.Join(got, ",") != strings.Join(want, ",") {
		t.Fatalf("revisions %v, want %v", got, want)
	}
	if _, doc, _ := e.s.Get(r.DesignID); string(doc) != "<p>3</p>" {
		t.Fatalf("current document %q", doc)
	}
}

func TestASaveAgainstAnOldRevisionConflictsAndWritesNothing(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "c1", "p1", "Kyoto", "<p>1</p>")
	if _, err := e.s.Save(r.DesignID, 1, []byte("<p>2</p>"), Author{"user", "d"}); err != nil {
		t.Fatal(err)
	}
	before := e.version()
	_, err := e.s.Save(r.DesignID, 1, []byte("<p>late</p>"), Author{"user", "d2"})
	is(t, err, ErrConflict)
	e.reopen()
	if e.version() != before || len(e.revisions(r.DesignID)) != 2 {
		t.Fatal("a conflicting save changed the library")
	}
	_, err = e.s.Save("0194b3a0-0000-7000-8000-000000000999", 1, []byte("x"), Author{"user", "d"})
	is(t, err, ErrNotFound)
}

func TestAFolderMoveAddsNoRevisionAndKeepsContentActivity(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "c1", "p1", "Kyoto", "<p>1</p>")
	updated := e.summary(r.DesignID).UpdatedAt
	f := e.folder("Editorial", r.DesignID)
	e.reopen()
	d := e.summary(r.DesignID)
	if d.FolderID == nil || *d.FolderID != f.FolderID || d.UpdatedAt != updated || d.ContentRev != 1 || len(e.revisions(r.DesignID)) != 1 {
		t.Fatalf("after move %+v", d)
	}
}

func TestEveryCatalogChangeAdvancesTheVersionAndANoOpMoveDoesNot(t *testing.T) {
	e := newEnv(t)
	v0 := e.version()
	if v0 != 1 {
		t.Fatalf("a new library starts at version %d", v0)
	}
	r := e.import1("a1", "c1", "p1", "Kyoto", "<p>1</p>")
	f := e.folder("Editorial", r.DesignID)
	if !(r.CatalogVersion > v0 && f.CatalogVersion > r.CatalogVersion) {
		t.Fatalf("versions %d %d %d", v0, r.CatalogVersion, f.CatalogVersion)
	}
	noop, err := e.s.Move([]string{r.DesignID}, &f.FolderID, f.CatalogVersion)
	if err != nil || noop.CatalogVersion != f.CatalogVersion {
		t.Fatalf("no-op move: %+v %v", noop, err)
	}
	e.reopen()
	if e.version() != f.CatalogVersion {
		t.Fatal("a no-op move moved the version")
	}
}

func TestABatchWithOneMissingDesignMovesNothing(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	b := e.import1("a1", "c2", "p2", "B", "<p>b</p>")
	f := e.folder("Summer")
	v := e.version()
	_, err := e.s.Move([]string{a.DesignID, b.DesignID, "0194b3a0-0000-7000-8000-000000000999"}, &f.FolderID, v)
	is(t, err, ErrNotFound)
	_, err = e.s.CreateFolder(e.s.newID(), "Autumn", v, []string{a.DesignID, "0194b3a0-0000-7000-8000-000000000999"})
	is(t, err, ErrNotFound)
	e.reopen()
	p, _ := e.s.List("")
	if p.CatalogVersion != v || len(p.Folders) != 1 {
		t.Fatalf("a failed batch left folders %v at version %d", p.Folders, p.CatalogVersion)
	}
	for _, d := range p.Designs {
		if d.FolderID != nil {
			t.Fatalf("%s moved despite the failed batch", d.Title)
		}
	}
}

func TestAMoveToNoFolderFilesTheDesignsAndANewFolderTakesThemInOneStep(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	b := e.import1("a1", "c2", "p2", "B", "<p>b</p>")
	f := e.folder("Summer", a.DesignID, b.DesignID)
	e.reopen()
	for _, id := range []string{a.DesignID, b.DesignID} {
		if d := e.summary(id); d.FolderID == nil || *d.FolderID != f.FolderID {
			t.Fatalf("%s is not in the new folder", id)
		}
	}
	if _, err := e.s.Move([]string{a.DesignID, a.DesignID}, nil, e.version()); err != nil {
		t.Fatal(err)
	}
	e.reopen()
	if d := e.summary(a.DesignID); d.FolderID != nil {
		t.Fatal("design is still filed")
	}
	if d := e.summary(b.DesignID); d.FolderID == nil {
		t.Fatal("the other design left its folder")
	}
}

func TestAMoveIntoAMissingFolderOrWithBadIdsIsRefused(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	v := e.version()
	gone := "0194b3a0-0000-7000-8000-0000000000f9"
	_, err := e.s.Move([]string{a.DesignID}, &gone, v)
	is(t, err, ErrNotFound)
	_, err = e.s.Move(nil, nil, v)
	is(t, err, ErrInvalid)
	_, err = e.s.Move([]string{"not-an-id"}, nil, v)
	is(t, err, ErrInvalid)
	many := make([]string, MaxMove+1)
	for i := range many {
		many[i] = e.s.newID()
	}
	_, err = e.s.Move(many, nil, v)
	is(t, err, ErrInvalid)
}

func TestAMoveAgainstAnOldCatalogVersionConflicts(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	f := e.folder("Summer")
	_, err := e.s.Move([]string{a.DesignID}, &f.FolderID, f.CatalogVersion-1)
	is(t, err, ErrConflict)
	_, err = e.s.RenameFolder(f.FolderID, "Autumn", f.CatalogVersion-1)
	is(t, err, ErrConflict)
	_, err = e.s.DeleteFolder(f.FolderID, f.CatalogVersion-1)
	is(t, err, ErrConflict)
	_, err = e.s.CreateFolder(e.s.newID(), "Winter", f.CatalogVersion-1, nil)
	is(t, err, ErrConflict)
	e.reopen()
	if d := e.summary(a.DesignID); d.FolderID != nil {
		t.Fatal("a stale move was applied")
	}
}

func TestFolderNamesAreTrimmedLimitedAndUniqueWithoutRegardForCase(t *testing.T) {
	e := newEnv(t)
	e.folder("  Editorial  ")
	create := func(name string) error {
		_, err := e.s.CreateFolder(e.s.newID(), name, e.version(), nil)
		return err
	}
	for _, name := range []string{"", "   ", "\t\n", "editorial", "EDITORIAL ", "Unfiled", " unfiled", "UNFILED", strings.Repeat("a", 61), "bad\x00name", "bad\xffutf8"} {
		is(t, create(name), ErrInvalid)
	}
	for _, name := range []string{strings.Repeat("é", 60), "<b>bold</b>", "../etc"} {
		if err := create(name); err != nil {
			t.Fatalf("%q: %v", name, err)
		}
	}
	p, _ := e.s.List("")
	if p.Folders[0].Name != "Editorial" {
		t.Fatalf("name kept as %q", p.Folders[0].Name)
	}
}

func TestRenamingKeepsIdentityAndMembersAndRefusesTakenNames(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	f := e.folder("Summer", a.DesignID)
	other := e.folder("Autumn")
	_, err := e.s.RenameFolder(f.FolderID, "autumn", e.version())
	is(t, err, ErrInvalid)
	_, err = e.s.RenameFolder(f.FolderID, "Unfiled", e.version())
	is(t, err, ErrInvalid)
	_, err = e.s.RenameFolder(other.FolderID, "AUTUMN", e.version())
	if err != nil {
		t.Fatalf("a folder may change only the case of its own name: %v", err)
	}
	r, err := e.s.RenameFolder(f.FolderID, "Summer 2027", e.version())
	if err != nil || r.FolderID != f.FolderID {
		t.Fatalf("%+v %v", r, err)
	}
	e.reopen()
	p, _ := e.s.List("")
	names := map[string]string{}
	for _, fo := range p.Folders {
		names[fo.ID] = fo.Name
	}
	if names[f.FolderID] != "Summer 2027" || names[other.FolderID] != "AUTUMN" {
		t.Fatalf("names %v", names)
	}
	if d := e.summary(a.DesignID); d.FolderID == nil || *d.FolderID != f.FolderID {
		t.Fatal("rename dropped a member")
	}
	_, err = e.s.RenameFolder("0194b3a0-0000-7000-8000-0000000000f9", "X", e.version())
	is(t, err, ErrNotFound)
}

func TestDeletingAFolderMovesEveryMemberToUnfiledAndKeepsTheDesigns(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	b := e.import1("a1", "c2", "p2", "B", "<p>b</p>")
	f := e.folder("Summer", a.DesignID, b.DesignID)
	keep := e.folder("Keep")
	if _, err := e.s.DeleteFolder(f.FolderID, e.version()); err != nil {
		t.Fatal(err)
	}
	e.reopen()
	p, _ := e.s.List("")
	if len(p.Folders) != 1 || p.Folders[0].ID != keep.FolderID || len(p.Designs) != 2 {
		t.Fatalf("catalog %+v", p)
	}
	for _, d := range p.Designs {
		if d.FolderID != nil || d.ContentRev != 1 {
			t.Fatalf("%s: %+v", d.Title, d)
		}
	}
	if _, doc, _ := e.s.Get(a.DesignID); string(doc) != "<p>a</p>" {
		t.Fatal("content lost")
	}
	_, err := e.s.DeleteFolder(f.FolderID, e.version())
	is(t, err, ErrNotFound)
}

func TestCreatingAFolderTwiceWithTheSameCreateIdMakesOne(t *testing.T) {
	e := newEnv(t)
	a := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	id := e.s.newID()
	v := e.version()
	first, err := e.s.CreateFolder(id, "Summer", v, []string{a.DesignID})
	if err != nil {
		t.Fatal(err)
	}
	e.reopen()
	again, err := e.s.CreateFolder(id, "Summer", v, []string{a.DesignID})
	if err != nil || again.FolderID != first.FolderID || again.CatalogVersion != first.CatalogVersion {
		t.Fatalf("replay %+v %v, first %+v", again, err, first)
	}
	_, err = e.s.CreateFolder(id, "Different", e.version(), nil)
	is(t, err, ErrInvalid)
	if p, _ := e.s.List(""); len(p.Folders) != 1 {
		t.Fatalf("%d folders", len(p.Folders))
	}
}

func TestRemovingAProjectKeepsItsDesignsWithoutAProjectAndMovesTheVersion(t *testing.T) {
	e := newEnv(t)
	dir := t.TempDir()
	reg, err := registry.Open(e.db)
	if err != nil {
		t.Fatal(err)
	}
	if err := reg.AddProject(dir, nil); err != nil {
		t.Fatal(err)
	}
	var id string
	if err := e.db.QueryRow(`SELECT id FROM projects WHERE path = ?`, dir).Scan(&id); err != nil {
		t.Fatal(err)
	}
	kept := e.import1("a1", "c1", id, "Kyoto", "<p>k</p>")
	f := e.folder("Summer", kept.DesignID)
	other := e.import1("a1", "c2", "p1", "Orbit", "<p>o</p>")
	sub, cancel := e.s.Subscribe()
	defer cancel()
	before := e.version()
	if err := reg.RemoveProject(dir); err != nil {
		t.Fatal(err)
	}
	if err := e.s.Reload(); err != nil {
		t.Fatal(err)
	}
	e.reopen()
	reg, err = registry.Open(e.db)
	if err != nil {
		t.Fatal(err)
	}
	d, doc, err := e.s.Get(kept.DesignID)
	if err != nil || d.ProjectID != nil || string(doc) != "<p>k</p>" || d.FolderID == nil || *d.FolderID != f.FolderID {
		t.Fatalf("after removal %+v %q %v", d, doc, err)
	}
	if o := e.summary(other.DesignID); o.ProjectID == nil || *o.ProjectID != "p1" {
		t.Fatal("another project's design changed")
	}
	if e.version() <= before {
		t.Fatal("the catalog version didn't move")
	}
	select {
	case ev := <-sub:
		if ev.CatalogVersion <= before {
			t.Fatalf("event %+v", ev)
		}
	case <-time.After(time.Second):
		t.Fatal("no change event for the removal")
	}
	if err := reg.AddProject(dir, nil); err != nil {
		t.Fatal(err)
	}
	if d := e.summary(kept.DesignID); d.ProjectID != nil {
		t.Fatal("a project added at the same path took the design back")
	}
}

func TestTheCatalogPagesBy100AndACursorFromAnOlderVersionConflicts(t *testing.T) {
	e := newEnv(t)
	tx, err := e.db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 230; i++ {
		if _, err := tx.Exec(`INSERT INTO designs (id, project_id, origin_host_id, title, content_rev, created_at, updated_at) VALUES (?, 'p1', 'h1', 't', 1, 1, 1)`, e.s.newID()); err != nil {
			t.Fatal(err)
		}
	}
	if err := tx.Commit(); err != nil {
		t.Fatal(err)
	}
	e.folder("Empty")
	var seen = map[string]bool{}
	cursor, pages := "", 0
	for {
		p, err := e.s.List(cursor)
		if err != nil {
			t.Fatal(err)
		}
		pages++
		if len(p.Designs) > PageSize || len(p.Folders) != 1 {
			t.Fatalf("page %d holds %d designs and %d folders", pages, len(p.Designs), len(p.Folders))
		}
		for _, d := range p.Designs {
			if seen[d.ID] {
				t.Fatalf("%s listed twice", d.ID)
			}
			seen[d.ID] = true
		}
		if p.Next == "" {
			break
		}
		if pages == 1 {
			e.import1("a1", "late", "p1", "late", "<p>")
			_, err := e.s.List(p.Next)
			is(t, err, ErrConflict)
			p, _ = e.s.List("")
			if p.Next == "" {
				t.Fatal("no second page")
			}
			seen = map[string]bool{}
			for _, d := range p.Designs {
				seen[d.ID] = true
			}
		}
		cursor = p.Next
	}
	if len(seen) != 231 || pages != 3 {
		t.Fatalf("%d designs in %d pages", len(seen), pages)
	}
	_, err = e.s.List("garbage")
	is(t, err, ErrInvalid)
}

func TestListingNeverReadsADocument(t *testing.T) {
	e := newEnv(t)
	e.import1("a1", "c1", "p1", "A", strings.Repeat("x", 1000))
	p, _ := e.s.List("")
	if len(p.Designs) != 1 || p.Designs[0].Title != "A" {
		t.Fatalf("%+v", p)
	}
}

func TestOnlyTheLatest50RevisionsAndOriginPinnedOnesKeepTheirBodies(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "c1", "p1", "A", "<p>0</p>")
	rev := int64(1)
	for i := 0; i < 59; i++ {
		got, err := e.s.Save(r.DesignID, rev, []byte("<p>x</p>"), Author{"user", "d"})
		if err != nil {
			t.Fatal(err)
		}
		rev = got.ContentRev
	}
	e.reopen()
	rows := e.revisions(r.DesignID)
	if len(rows) != 60 {
		t.Fatalf("%d revisions, metadata of every one must stay", len(rows))
	}
	for i, row := range rows {
		pruned := strings.HasSuffix(row, "/pruned")
		wantPruned := i+1 <= 10 && i != 0
		if pruned != wantPruned {
			t.Fatalf("revision %d: %s", i+1, row)
		}
	}
	if _, doc, _ := e.s.Get(r.DesignID); string(doc) != "<p>x</p>" {
		t.Fatal("current document unreadable")
	}
}

func TestARevisionRowCanNeitherBeRewrittenNorDeleted(t *testing.T) {
	e := newEnv(t)
	r := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	for _, q := range []string{
		`UPDATE design_revisions SET html = '<p>edited</p>'`,
		`UPDATE design_revisions SET parent_rev = 7`,
		`UPDATE design_revisions SET author_ref = 'someone'`,
		`DELETE FROM design_revisions`,
	} {
		if _, err := e.db.Exec(q); err == nil {
			t.Fatalf("%s succeeded", q)
		}
	}
	if _, doc, _ := e.s.Get(r.DesignID); string(doc) != "<p>a</p>" {
		t.Fatal("revision changed")
	}
}

func TestIdsAreUniqueUUIDv7s(t *testing.T) {
	e := newEnv(t)
	seen := map[string]bool{}
	last := ""
	for i := 0; i < 1000; i++ {
		id := e.s.newID()
		if len(id) != 36 || id[14] != '7' || seen[id] || id <= last {
			t.Fatalf("id %q after %q", id, last)
		}
		seen[id], last = true, id
	}
}

func TestChangesAreAnnouncedOnlyAfterTheyCommit(t *testing.T) {
	e := newEnv(t)
	sub, cancel := e.s.Subscribe()
	defer cancel()
	r := e.import1("a1", "c1", "p1", "A", "<p>a</p>")
	ev := <-sub
	if ev.DesignID != r.DesignID || ev.ContentRev != 1 || ev.CatalogVersion != r.CatalogVersion {
		t.Fatalf("import event %+v", ev)
	}
	if _, err := e.s.Save(r.DesignID, 7, []byte("x"), Author{"user", "d"}); err == nil {
		t.Fatal("stale save worked")
	}
	f := e.folder("Summer")
	if ev := <-sub; ev.DesignID != "" || ev.CatalogVersion != f.CatalogVersion {
		t.Fatalf("folder event %+v", ev)
	}
	select {
	case ev := <-sub:
		t.Fatalf("a failed write announced %+v", ev)
	default:
	}
}
