package mcp

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/design"
	"pocketd/internal/designagent"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

type designs struct {
	store  *design.Store
	router *designagent.Router
}

// withDesigns gives the fixture's toolkit a design library in which the calling session's folder, /repo, is project p1.
func (f *fixture) withDesigns(t *testing.T) *designs {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	for id, path := range map[string]string{"p1": "/repo", "p2": "/other"} {
		if _, err := db.Exec(`INSERT INTO projects (id, path, position) VALUES (?, ?, 0)`, id, path); err != nil {
			t.Fatal(err)
		}
	}
	store, err := design.Open(db, "h1")
	if err != nil {
		t.Fatal(err)
	}
	router := &designagent.Router{HostID: "h1", Timeout: 300 * time.Millisecond}
	f.tools.SetDesigns(&designagent.Service{Store: store, Router: router, Project: func(cwd string) (string, bool) {
		p, ok := map[string]string{"/repo": "p1", "/other": "p2"}[cwd]
		return p, ok
	}})
	return &designs{store, router}
}

func TestDesignToolsAreFoundBySearchAndNeedTheLibrary(t *testing.T) {
	f := newFixture(t)
	sc := f.ok(t, "tool_search", `{"query":"design"}`)
	var names []string
	for _, x := range sc["tools"].([]any) {
		names = append(names, x.(map[string]any)["name"].(string))
	}
	for _, want := range []string{"design_read", "design_save", "design_review"} {
		if !contains(names, want) {
			t.Errorf("tool_search design = %v, missing %s", names, want)
		}
	}
	for _, tool := range []string{"design_read", "design_save", "design_review"} {
		if sc, isErr := f.call(t, tool, `{}`); !isErr || errorCode(sc) != "unavailable" {
			t.Errorf("%s with no library: %v", tool, sc)
		}
	}
}

func contains(list []string, s string) bool {
	for _, x := range list {
		if x == s {
			return true
		}
	}
	return false
}

func TestAnAgentSavesReadsAndUpdatesItsDesignThroughTheTools(t *testing.T) {
	f := newFixture(t)
	d := f.withDesigns(t)
	made := f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	if made["created"] != true || made["contentRev"] != float64(1) || made["designId"] == "" {
		t.Fatalf("created %v", made)
	}
	got := f.ok(t, "design_read", `{}`)
	if got["html"] != "<h1>Kyoto</h1>" || got["designId"] != made["designId"] || got["contentRev"] != float64(1) || got["title"] != "Kyoto" {
		t.Fatalf("read %v", got)
	}
	up := f.ok(t, "design_save", `{"html":"<h1>Kyoto 2</h1>","expectedDesignId":`+jsonString(got["designId"].(string))+`,"expectedContentRev":1,"target":"h1"}`)
	if up["contentRev"] != float64(2) || up["created"] != false {
		t.Fatalf("updated %v", up)
	}
	sum, doc, err := d.store.Get(made["designId"].(string))
	if err != nil || sum.ContentRev != 2 || string(doc) != "<h1>Kyoto 2</h1>" {
		t.Fatalf("stored %+v %q %v", sum, doc, err)
	}
}

func TestADesignToolRefusesAnAgentToNameItsOwnIdentityOrTarget(t *testing.T) {
	f := newFixture(t)
	f.withDesigns(t)
	f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	for tool, args := range map[string]string{
		"design_read":   `{"designId":"0194b3a0-0000-7000-8000-000000000001"}`,
		"design_save":   `{"agentId":"other","html":"<p>x</p>","expectedContentRev":1}`,
		"design_review": `{"hostId":"h2"}`,
	} {
		if sc, isErr := f.call(t, tool, args); !isErr || errorCode(sc) != "invalid_request" {
			t.Errorf("%s %s: %v", tool, args, sc)
		}
	}
}

func TestAnAgentReachesNothingInAnotherProjectEvenInTheSameFolder(t *testing.T) {
	f := newFixture(t)
	d := f.withDesigns(t)
	theirs, err := d.store.AgentCreate(design.Access{AgentID: "someone", ProjectID: "p2"}, "Theirs", []byte("<p>secret</p>"))
	if err != nil {
		t.Fatal(err)
	}
	mine, err := d.store.AgentCreate(design.Access{AgentID: "parent", ProjectID: "p1"}, "Mine", []byte("<p>mine</p>"))
	if err != nil {
		t.Fatal(err)
	}
	cid := "0194b3a0-0000-7000-8000-0000000000f1"
	if _, err := d.store.CreateFolder(cid, "Shared", 3, []string{theirs.DesignID, mine.DesignID}); err != nil {
		t.Fatal(err)
	}
	got := f.ok(t, "design_read", `{}`)
	if got["designId"] != mine.DesignID || strings.Contains(got["html"].(string), "secret") {
		t.Fatalf("read %v", got)
	}
	if _, err := d.store.Bind(design.Access{AgentID: "parent", ProjectID: "p1"}, theirs.DesignID); err == nil {
		t.Fatal("the owner's bind crossed projects")
	}
	// Once the design's project is gone the agent's access ends, though its binding stays.
	if _, err := d.store.Bind(design.Access{AgentID: "parent", ProjectID: "p1"}, mine.DesignID); err != nil {
		t.Fatal(err)
	}
	f.host.mu.Lock()
	f.host.parent.Cwd = "/other"
	f.host.mu.Unlock()
	sc, isErr := f.call(t, "design_read", `{}`)
	if !isErr || errorCode(sc) != "forbidden" || strings.Contains(sc["error"].(map[string]any)["message"].(string), "mine") {
		t.Fatalf("read from another project: %v", sc)
	}
}

func TestAStaleRevisionIsAConflictAndSavesNothing(t *testing.T) {
	f := newFixture(t)
	d := f.withDesigns(t)
	made := f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	id := jsonString(made["designId"].(string))
	f.ok(t, "design_save", `{"html":"<h1>2</h1>","expectedDesignId":`+id+`,"expectedContentRev":1}`)
	sc, isErr := f.call(t, "design_save", `{"html":"<h1>stale</h1>","expectedDesignId":`+id+`,"expectedContentRev":1}`)
	if !isErr || errorCode(sc) != "conflict" {
		t.Fatalf("got %v", sc)
	}
	if sum, _, _ := d.store.Get(made["designId"].(string)); sum.ContentRev != 2 {
		t.Fatalf("revision %d", sum.ContentRev)
	}
}

func TestAnUpdateALaterSliceAndAReviewMustNameTheBoundDesign(t *testing.T) {
	f := newFixture(t)
	f.withDesigns(t)
	made := f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	id, other := jsonString(made["designId"].(string)), `"0194b3a0-0000-7000-8000-000000000001"`
	for _, c := range []struct{ tool, args, code string }{
		{"design_save", `{"html":"<p>x</p>","expectedContentRev":1}`, "invalid_request"},
		{"design_save", `{"html":"<p>x</p>","expectedDesignId":` + id + `}`, "invalid_request"},
		{"design_save", `{"html":"<p>x</p>","expectedDesignId":` + other + `,"expectedContentRev":1}`, "conflict"},
		{"design_read", `{"offset":4,"expectedContentRev":1}`, "invalid_request"},
		{"design_read", `{"offset":4,"expectedDesignId":` + other + `,"expectedContentRev":1}`, "conflict"},
		{"design_review", `{}`, "invalid_request"},
		{"design_review", `{"expectedDesignId":` + other + `}`, "conflict"},
	} {
		if sc, isErr := f.call(t, c.tool, c.args); !isErr || errorCode(sc) != c.code {
			t.Errorf("%s %s: %v, want %s", c.tool, c.args, sc, c.code)
		}
	}
	if got := f.ok(t, "design_read", `{"offset":4,"expectedDesignId":`+id+`,"expectedContentRev":1}`); got["html"] != "Kyoto</h1>" {
		t.Fatalf("later slice %v", got)
	}
}

func TestReviewWithNoDesktopIsAnUnavailableResultNotAPass(t *testing.T) {
	f := newFixture(t)
	f.withDesigns(t)
	made := f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	got := f.ok(t, "design_review", `{"expectedDesignId":`+jsonString(made["designId"].(string))+`,"viewports":["phone"],"targets":["h1"]}`)
	if got["status"] != "unavailable" || got["reason"] != "no_desktop" || got["captures"] != nil || got["contentRev"] != float64(1) {
		t.Fatalf("got %v", got)
	}
}

func TestReviewTheDesktopNeverAnswersTimesOutAndACancelledCallStops(t *testing.T) {
	f := newFixture(t)
	d := f.withDesigns(t)
	made := f.ok(t, "design_save", `{"title":"Kyoto","html":"<h1>Kyoto</h1>"}`)
	sent := make(chan any, 8)
	desk := &designagent.Desktop{Done: make(chan struct{}), Send: func(_ context.Context, m any) error { sent <- m; return nil }}
	t.Cleanup(d.router.Connect(desk))
	d.router.Present(desk, "parent")

	args := `{"expectedDesignId":` + jsonString(made["designId"].(string)) + `}`
	got := f.ok(t, "design_review", args)
	if got["status"] != "unavailable" || got["reason"] != "timeout" {
		t.Fatalf("timeout: %v", got)
	}
	d.router.Timeout = 5 * time.Second
	ctx, cancel := context.WithCancel(t.Context())
	done := make(chan map[string]any, 1)
	go func() {
		res, _ := f.tools.Call(ctx, Grant{Terminal: "t-parent"}, "design_review", json.RawMessage(args))
		done <- res
	}()
	var asked proto.DesignReview
	for asked.ID == "" {
		if r, ok := (<-sent).(proto.DesignReview); ok && r.ContentRev == 1 && r.ID != "" {
			asked = r
		}
	}
	cancel()
	res := <-done
	if sc := res["structuredContent"].(map[string]any); sc["reason"] != "cancelled" {
		t.Fatalf("cancel: %v", sc)
	}
}

func TestReadingALargeDesignComesInSlicesTheCallerPages(t *testing.T) {
	f := newFixture(t)
	f.withDesigns(t)
	html := "<p>" + strings.Repeat("x", 200<<10) + "</p>"
	f.ok(t, "design_save", `{"title":"Big","html":`+jsonString(html)+`}`)
	first := f.ok(t, "design_read", `{}`)
	if len(first["html"].(string)) > 32<<10 || first["nextOffset"] == nil || first["totalBytes"] != float64(len(html)) {
		t.Fatalf("first slice %d bytes, next %v", len(first["html"].(string)), first["nextOffset"])
	}
	if _, isErr := f.call(t, "design_read", `{"limit":9999999}`); !isErr {
		t.Fatal("accepted a limit over the bound")
	}
}

func TestADesignCanBeSavedFromAFileTheAgentWrote(t *testing.T) {
	f := newFixture(t)
	f.withDesigns(t)
	dir := t.TempDir()
	page := filepath.Join(dir, "page.html")
	os.WriteFile(page, []byte("<h1>from a file</h1>"), 0o600)
	f.ok(t, "design_save", `{"title":"File","path":`+jsonString(page)+`}`)
	if got := f.ok(t, "design_read", `{}`); got["html"] != "<h1>from a file</h1>" {
		t.Fatalf("read %v", got)
	}
}

func jsonString(s string) string {
	b, _ := json.Marshal(s)
	return string(b)
}
