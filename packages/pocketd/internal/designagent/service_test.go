package designagent

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/design"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

type world struct {
	t      *testing.T
	store  *design.Store
	router *Router
	svc    *Service
	cwd    string
}

func newWorld(t *testing.T) *world {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	for _, id := range []string{"p1", "p2"} {
		if _, err := db.Exec(`INSERT INTO projects (id, path, position) VALUES (?, ?, 0)`, id, "/"+id); err != nil {
			t.Fatal(err)
		}
	}
	store, err := design.Open(db, "h1")
	if err != nil {
		t.Fatal(err)
	}
	router := &Router{HostID: "h1", Timeout: 2 * time.Second}
	svc := &Service{Store: store, Router: router, Project: func(cwd string) (string, bool) {
		p, ok := map[string]string{"/p1": "p1", "/p1/sub": "p1", "/p2": "p2"}[cwd]
		return p, ok
	}}
	return &world{t: t, store: store, router: router, svc: svc, cwd: "/p1"}
}

func (w *world) caller(agent string) Caller { return Caller{AgentID: agent, Cwd: w.cwd} }

func (w *world) create(agent, html string) design.Result {
	w.t.Helper()
	r, err := w.svc.Save(w.t.Context(), w.caller(agent), SaveArgs{HTML: html, Title: "Kyoto"})
	if err != nil {
		w.t.Fatal(err)
	}
	return design.Result{DesignID: r.DesignID, ContentRev: r.ContentRev}
}

func TestAnAgentCreatesReadsAndUpdatesItsDesign(t *testing.T) {
	w := newWorld(t)
	r, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<h1>Kyoto</h1>", Title: "Kyoto"})
	if err != nil || r.ContentRev != 1 || r.Title != "Kyoto" || r.DesignID == "" {
		t.Fatalf("created %+v, %v", r, err)
	}
	got, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{})
	if err != nil || got.HTML != "<h1>Kyoto</h1>" || got.ContentRev != 1 || got.DesignID != r.DesignID || got.NextOffset != nil {
		t.Fatalf("read %+v, %v", got, err)
	}
	rev := int64(1)
	up, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<h1>Kyoto 2</h1>", ExpectedDesign: r.DesignID, ExpectedRev: &rev})
	if err != nil || up.ContentRev != 2 || up.DesignID != r.DesignID {
		t.Fatalf("updated %+v, %v", up, err)
	}
	_, err = w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<h1>again</h1>", ExpectedDesign: r.DesignID, ExpectedRev: &rev})
	if !errors.Is(err, design.ErrConflict) {
		t.Fatalf("stale save: %v", err)
	}
}

// rebind gives a1's chat a design at revision 1, then binds it to another one, also at revision 1.
func (w *world) rebind(html, otherHTML string) (from, to design.Result) {
	w.t.Helper()
	from = w.create("a1", html)
	to = w.create("a9", otherHTML)
	if _, err := w.store.Bind(design.Access{AgentID: "a1", ProjectID: "p1"}, to.DesignID); err != nil {
		w.t.Fatal(err)
	}
	return from, to
}

func TestASaveOfAPageReadBeforeARebindConflictsEvenAfterTheNewDesignIsRead(t *testing.T) {
	w := newWorld(t)
	old, bound := w.rebind("<h1>Kyoto</h1>", "<h1>Other</h1>")
	if _, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{}); err != nil {
		t.Fatal(err)
	}
	rev := int64(1)
	save := SaveArgs{HTML: "<h1>Kyoto 2</h1>", ExpectedDesign: old.DesignID, ExpectedRev: &rev}
	if _, err := w.svc.Save(t.Context(), w.caller("a1"), save); !errors.Is(err, design.ErrConflict) {
		t.Errorf("save of the old design's page: %v", err)
	}
	if d, doc, err := w.store.Get(bound.DesignID); err != nil || d.ContentRev != 1 || string(doc) != "<h1>Other</h1>" {
		t.Fatalf("the bound design is now %+v %q, %v", d, doc, err)
	}
	save.ExpectedDesign = bound.DesignID
	if r, err := w.svc.Save(t.Context(), w.caller("a1"), save); err != nil || r.DesignID != bound.DesignID || r.ContentRev != 2 {
		t.Fatalf("save naming the bound design: %+v, %v", r, err)
	}
}

func TestALaterSliceConflictsOnceTheChatIsReboundEvenAtTheSameRevisionNumber(t *testing.T) {
	w := newWorld(t)
	old, bound := w.rebind("<h1>Kyoto</h1>", "<h1>Other</h1>")
	if got, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Offset: 4, ExpectedDesign: old.DesignID, ExpectedRev: 1}); !errors.Is(err, design.ErrConflict) {
		t.Errorf("a later slice of the old design: %+v, %v", got, err)
	}
	if got, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Offset: 4, ExpectedDesign: bound.DesignID, ExpectedRev: 1}); err != nil || got.HTML != "Other</h1>" {
		t.Errorf("a later slice of the bound design: %+v, %v", got, err)
	}
}

func TestAnUpdateOrLaterSliceThatDoesNotNameItsDesignIsRefused(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	rev := int64(1)
	for _, bad := range []SaveArgs{{HTML: "<p>x</p>", ExpectedRev: &rev}, {HTML: "<p>x</p>", ExpectedDesign: made.DesignID}} {
		if _, err := w.svc.Save(t.Context(), w.caller("a1"), bad); !errors.Is(err, design.ErrInvalid) {
			t.Errorf("save %+v: %v", bad, err)
		}
	}
	if _, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Offset: 4, ExpectedRev: 1}); !errors.Is(err, design.ErrInvalid) {
		t.Errorf("read: %v", err)
	}
}

func TestACreateWithoutATitleTakesThePagesTitleElseUntitledDesign(t *testing.T) {
	for _, c := range []struct{ html, want string }{
		{"<html><head><TITLE lang=en>\n Kyoto &amp;  Osaka \n</TITLE></head></html>", "Kyoto & Osaka"},
		{"<h1>no title</h1>", "Untitled design"},
		{"<title>  </title><p>x</p>", "Untitled design"},
		{"<title>" + strings.Repeat("é", design.MaxTitle+5) + "</title>", strings.Repeat("é", design.MaxTitle)},
	} {
		r, err := newWorld(t).svc.Save(t.Context(), Caller{AgentID: "a1", Cwd: newWorld(t).cwd}, SaveArgs{HTML: c.html})
		if err != nil || r.Title != c.want {
			t.Errorf("%.40q: title %q, %v; want %q", c.html, r.Title, err, c.want)
		}
	}
}

func TestAnUpdateTakesNoTitleAndBadSavesAreRefused(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<p>x</p>")
	rev := int64(1)
	if _, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<p>y</p>", Title: "New", ExpectedDesign: made.DesignID, ExpectedRev: &rev}); !errors.Is(err, design.ErrInvalid) {
		t.Fatalf("update with a title: %v", err)
	}
	for _, bad := range []SaveArgs{{}, {HTML: "<p>x</p>", Path: "/x.html", Title: "T"}, {HTML: strings.Repeat("a", proto.MaxDesignDocument+1), Title: "T"}} {
		if _, err := newWorld(t).svc.Save(t.Context(), w.caller("a9"), bad); err == nil {
			t.Errorf("accepted %.30q", bad.HTML)
		}
	}
}

func TestARelativePathIsRefusedEvenWhenTheFileIsInTheAgentsCwd(t *testing.T) {
	w := newWorld(t)
	w.cwd = t.TempDir()
	w.svc.Project = func(cwd string) (string, bool) { return "p1", cwd == w.cwd }
	os.WriteFile(filepath.Join(w.cwd, "page.html"), []byte("<p>x</p>"), 0o600)
	if _, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{Path: "page.html", Title: "T"}); !errors.Is(err, design.ErrInvalid) {
		t.Fatalf("relative path: %v", err)
	}
}

func TestAnAgentOutsideEveryProjectDoesNothing(t *testing.T) {
	w := newWorld(t)
	lost := Caller{AgentID: "a1", Cwd: "/home/me"}
	if _, err := w.svc.Save(t.Context(), lost, SaveArgs{HTML: "<p>x</p>", Title: "T"}); !errors.Is(err, design.ErrNoProject) {
		t.Fatalf("save: %v", err)
	}
	if _, err := w.svc.Read(t.Context(), lost, ReadArgs{}); !errors.Is(err, design.ErrNoProject) {
		t.Fatalf("read: %v", err)
	}
	if got, err := w.svc.ReviewDesign(t.Context(), lost, ReviewArgs{}); err == nil {
		t.Fatalf("review: %+v", got)
	}
}

func TestAnAgentInAnotherProjectCannotUseADesignItWasNeverBoundTo(t *testing.T) {
	w := newWorld(t)
	mine := w.create("a1", "<p>mine</p>")
	w.cwd = "/p2"
	if _, err := w.svc.Read(t.Context(), w.caller("a2"), ReadArgs{}); !errors.Is(err, design.ErrNotBound) {
		t.Fatalf("an unbound chat read: %v", err)
	}
	// Bound by the owner by mistake, it still can't cross projects.
	if _, err := w.store.Bind(design.Access{AgentID: "a2", ProjectID: "p2"}, mine.DesignID); !errors.Is(err, design.ErrForbidden) {
		t.Fatalf("bind across projects: %v", err)
	}
}

func TestReadingPagesALargeDesignOnRuneBoundariesAtOneRevision(t *testing.T) {
	w := newWorld(t)
	doc := strings.Repeat("é", 300)
	made := w.create("a1", doc)
	var got strings.Builder
	var offset int
	for range 10 {
		page, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Offset: offset, Limit: 101, ExpectedDesign: made.DesignID, ExpectedRev: 1})
		if err != nil {
			t.Fatal(err)
		}
		if page.TotalBytes != len(doc) || page.Offset != offset {
			t.Fatalf("page %+v", page)
		}
		got.WriteString(page.HTML)
		if page.NextOffset == nil {
			break
		}
		offset = *page.NextOffset
	}
	if got.String() != doc {
		t.Fatalf("paged back %d bytes, want %d", got.Len(), len(doc))
	}
	if _, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Offset: 1, ExpectedDesign: made.DesignID}); !errors.Is(err, design.ErrInvalid) {
		t.Fatalf("an offset inside a character: %v", err)
	}
	if _, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{ExpectedRev: 5}); !errors.Is(err, design.ErrConflict) {
		t.Fatalf("a read of a revision that isn't current: %v", err)
	}
}

func TestALimitSmallerThanACharacterStillMovesOn(t *testing.T) {
	w := newWorld(t)
	w.create("a1", "😀")
	page, err := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{Limit: 1})
	if err != nil {
		t.Fatal(err)
	}
	if page.HTML != "😀" || page.NextOffset != nil {
		t.Fatalf("page %+v", page)
	}
}

func TestSavingAFileReadsItWithTheSamePolicyAsHTMLRender(t *testing.T) {
	w := newWorld(t)
	dir := t.TempDir()
	good := filepath.Join(dir, "page.html")
	os.WriteFile(good, []byte("<h1>file</h1>"), 0o600)
	r, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{Path: good, Title: "File"})
	if err != nil {
		t.Fatal(err)
	}
	got, _ := w.svc.Read(t.Context(), w.caller("a1"), ReadArgs{})
	if got.DesignID != r.DesignID || got.HTML != "<h1>file</h1>" {
		t.Fatalf("read back %+v", got)
	}
	link := filepath.Join(dir, "link.html")
	os.Symlink(good, link)
	os.WriteFile(filepath.Join(dir, "notes.txt"), []byte("x"), 0o600)
	os.WriteFile(filepath.Join(dir, "bin.html"), []byte("a\x00b"), 0o600)
	os.WriteFile(filepath.Join(dir, "big.html"), []byte(strings.Repeat("a", proto.MaxDesignDocument+1)), 0o600)
	for _, p := range []string{link, filepath.Join(dir, "notes.txt"), filepath.Join(dir, "bin.html"), filepath.Join(dir, "big.html"), filepath.Join(dir, "gone.html")} {
		if _, err := newWorld(t).svc.Save(t.Context(), w.caller("a1"), SaveArgs{Path: p, Title: "X"}); err == nil {
			t.Errorf("saved %s", p)
		}
	}
}

func TestReviewAsksTheDesktopAtTheCurrentRevisionAndReturnsItsCaptures(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	go func() {
		req := d.nextReview(t)
		if req.DesignID != made.DesignID || req.ContentRev != 1 || len(req.Viewports) != 2 || req.Viewports[0].Name != "desktop" || req.Viewports[1].Name != "phone" || len(req.Targets) != 1 {
			t.Errorf("request %+v", req)
		}
		w.router.Answer(d.Desktop, req.ID, okResult(t, req))
	}()
	got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID, Targets: []string{"#hero"}})
	if err != nil || got.Status != "ok" || got.DesignID != made.DesignID || got.ContentRev != 1 || len(got.Captures) != 2 {
		t.Fatalf("got %+v", got)
	}
	if phases := phasesOf(d.activity(t)); len(phases) != 2 || phases[0] != "inspect" || phases[1] != "done" {
		t.Fatalf("phases %v", phases)
	}
}

func TestReviewWithoutADesktopSaysSoAndFabricatesNothing(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID})
	if err != nil || got.Status != "unavailable" || got.Reason != ReasonNoDesktop || len(got.Captures) != 0 || got.Message == "" {
		t.Fatalf("got %+v", got)
	}
}

func TestAReviewOfARevisionThatWasSavedOverIsStale(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	go func() {
		req := d.nextReview(t)
		rev := int64(1)
		if _, err := w.svc.Save(context.Background(), w.caller("a1"), SaveArgs{HTML: "<h1>Kyoto 2</h1>", ExpectedDesign: made.DesignID, ExpectedRev: &rev}); err != nil {
			t.Error(err)
		}
		w.router.Answer(d.Desktop, req.ID, okResult(t, req))
	}()
	got, _ := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID})
	if got.Status != "stale" || got.Reason != ReasonSavedSince || got.ContentRev != 2 || len(got.Captures) != 0 {
		t.Fatalf("got %+v", got)
	}
}

func TestAReviewOfADesignTheChatWasReboundIsStaleEvenAtTheSameRevisionNumber(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	other, err := w.store.AgentCreate(design.Access{AgentID: "a9", ProjectID: "p1"}, "Other", []byte("<h1>Other</h1>"))
	if err != nil {
		t.Fatal(err)
	}
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	go func() {
		req := d.nextReview(t)
		if _, err := w.store.Bind(design.Access{AgentID: "a1", ProjectID: "p1"}, other.DesignID); err != nil {
			t.Error(err)
		}
		w.router.Answer(d.Desktop, req.ID, okResult(t, req))
	}()
	got, _ := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID})
	if got.Status != "stale" || got.Reason != ReasonSavedSince || len(got.Captures) != 0 {
		t.Fatalf("got %+v", got)
	}
}

func TestAReviewNamesItsDesignAndConflictsOnceTheChatIsRebound(t *testing.T) {
	w := newWorld(t)
	old, bound := w.rebind("<h1>Kyoto</h1>", "<h1>Other</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	w.router.Timeout = 50 * time.Millisecond
	if got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: old.DesignID, ExpectedRev: 1}); !errors.Is(err, design.ErrConflict) {
		t.Errorf("review of the old design: %+v, %v", got, err)
	}
	if got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{}); !errors.Is(err, design.ErrInvalid) {
		t.Errorf("review of no named design: %+v, %v", got, err)
	}
	d.quiet(t)
	if got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: bound.DesignID}); err != nil || got.DesignID != bound.DesignID {
		t.Errorf("review of the bound design: %+v, %v", got, err)
	}
}

func TestReviewNamingARevisionThatIsNotCurrentIsStaleWithoutAskingTheDesktop(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	got, _ := w.svc.ReviewDesign(t.Context(), w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID, ExpectedRev: 3})
	if got.Status != "stale" || got.ContentRev != 1 {
		t.Fatalf("got %+v", got)
	}
	d.quiet(t)
}

func TestReviewRefusesViewportsAndTargetsItDoesNotKnow(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	for _, bad := range []ReviewArgs{
		{Viewports: []string{"watch"}},
		{Viewports: []string{"phone", "phone"}},
		{Targets: []string{"a\nb"}},
		{Targets: []string{"1", "2", "3", "4", "5", "6", "7", "8", "9"}},
	} {
		bad.ExpectedDesign = made.DesignID
		if got, err := w.svc.ReviewDesign(t.Context(), w.caller("a1"), bad); !errors.Is(err, design.ErrInvalid) {
			t.Errorf("%+v: %+v, %v", bad, got, err)
		}
	}
}

func TestACancelledReviewEndsItsActivityAsCancelled(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	ctx, cancel := context.WithCancel(t.Context())
	done := make(chan ReviewOutcome, 1)
	go func() {
		got, _ := w.svc.ReviewDesign(ctx, w.caller("a1"), ReviewArgs{ExpectedDesign: made.DesignID})
		done <- got
	}()
	d.nextReview(t)
	cancel()
	if got := <-done; got.Status != "unavailable" || got.Reason != ReasonCancelled {
		t.Fatalf("got %+v", got)
	}
	if got := d.activity(t); got[len(got)-1].Phase != "cancelled" {
		t.Fatalf("phases %v", phasesOf(got))
	}
}

func TestSavingTellsThePresentingDesktopWhatItDidAndWhereTheNewRevisionIs(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	rev := int64(1)
	if _, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<h1>2</h1>", ExpectedDesign: made.DesignID, ExpectedRev: &rev, Target: "#hero h1"}); err != nil {
		t.Fatal(err)
	}
	got := d.activity(t)
	if len(got) != 3 || got[0].Phase != "edit" || got[0].ContentRev != 1 || got[0].Target == nil || got[0].Target.Selector != "#hero h1" ||
		got[1].Phase != "saved" || got[1].ContentRev != 2 || got[2].Phase != "done" || got[2].DesignID != made.DesignID {
		t.Fatalf("events %+v", got)
	}
}

func TestAFailedSaveEndsItsActivityAsFailed(t *testing.T) {
	w := newWorld(t)
	made := w.create("a1", "<h1>Kyoto</h1>")
	d := newDesktop()
	t.Cleanup(w.router.Connect(d.Desktop))
	w.router.Present(d.Desktop, "a1")
	stale := int64(9)
	if _, err := w.svc.Save(t.Context(), w.caller("a1"), SaveArgs{HTML: "<h1>2</h1>", ExpectedDesign: made.DesignID, ExpectedRev: &stale}); !errors.Is(err, design.ErrConflict) {
		t.Fatalf("got %v", err)
	}
	if phases := phasesOf(d.activity(t)); len(phases) != 2 || phases[1] != "failed" {
		t.Fatalf("phases %v", phases)
	}
}

func phasesOf(events []proto.DesignActivity) (phases []string) {
	for _, e := range events {
		phases = append(phases, e.Phase)
	}
	return phases
}
