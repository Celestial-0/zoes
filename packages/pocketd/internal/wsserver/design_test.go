package wsserver

import (
	"database/sql"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/design"
	"pocketd/internal/devices"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
	"pocketd/internal/timeline"
)

type designEnv struct {
	db      *sql.DB
	path    string
	store   *design.Store
	project string
	pages   string
}

// designServer serves design.v1 over a database whose registry lists one project, and returns an owner socket.
func designServer(t *testing.T, who peer.Principal, opts ...func(*Server)) (*designEnv, *phone, func(id, call, title, html string, ok bool) string) {
	t.Helper()
	project, _ := filepath.EvalSymlinks(t.TempDir())
	return designServerAt(t, who, filepath.Join(t.TempDir(), "pocketd.db"), project, opts...)
}

// designServerAt is designServer over the database at path, which may already hold designs.
func designServerAt(t *testing.T, who peer.Principal, path, project string, opts ...func(*Server)) (*designEnv, *phone, func(id, call, title, html string, ok bool) string) {
	t.Helper()
	e := &designEnv{path: path, pages: t.TempDir(), project: project}
	e.db = dbtest.Open(t, e.path)
	reg, err := registry.Open(e.db)
	if err != nil {
		t.Fatal(err)
	}
	if err := reg.AddProject(e.project, nil); err != nil {
		t.Fatal(err)
	}
	if e.store, err = design.Open(e.db, "h1"); err != nil {
		t.Fatal(err)
	}
	agents, d, p := local(t, who, append([]func(*Server){func(s *Server) { s.Design, s.Registry, s.HostID = e.store, reg, "h1" }}, opts...)...)
	// render adds a successful html_render call to a chat running in the project and returns the page's path.
	render := func(agent, call, title, html string, ok bool) string {
		a, err := agents.Get(agent)
		if err != nil {
			agents.Add(agent, e.project, "claude", d)
			a, _ = agents.Get(agent)
		}
		path := filepath.Join(e.pages, call+".html")
		if err := os.WriteFile(path, []byte(html), 0o600); err != nil {
			t.Fatal(err)
		}
		out, _ := json.Marshal(map[string]string{"path": path, "title": title})
		o := string(out)
		a.Timeline.Apply(timeline.Event{Kind: "tool_start", Name: "mcp__zoes__html_render", ToolUseID: call, Input: json.RawMessage(`{}`)}, 1)
		a.Timeline.Apply(timeline.Event{Kind: "tool_end", ToolUseID: call, OK: ok, Output: &o}, 2)
		return path
	}
	return e, p, render
}

func (p *phone) design(id string, msg map[string]any) map[string]any {
	p.t.Helper()
	msg["id"] = id
	raw, _ := json.Marshal(msg)
	p.send(string(raw))
	return p.answer(id)
}

// changed is the next design.changed, past whatever else the server pushes.
func (p *phone) changed() map[string]any {
	p.t.Helper()
	for {
		if m := p.recv(); m["type"] == "design.changed" {
			return m
		}
	}
}

func b64(s string) string { return base64.StdEncoding.EncodeToString([]byte(s)) }

func TestAnOwnerIsOfferedDesignOnlyWhileTheStoreIsOpen(t *testing.T) {
	_, p, _ := designServer(t, peer.OwnerOf(1))
	p.send(`{"type":"hello","id":"h","clientId":"c","protocolVersion":3,"caps":["design.v1"]}`)
	if m := p.recv(); m["type"] != "hello.ok" || !strings.Contains(toJSON(m["caps"]), "design.v1") {
		t.Fatalf("with a store: %v", m)
	}
	_, _, closed := local(t, peer.OwnerOf(1))
	closed.send(`{"type":"hello","id":"h","clientId":"c","protocolVersion":3,"caps":["design.v1"]}`)
	if m := closed.recv(); strings.Contains(toJSON(m["caps"]), "design.v1") {
		t.Fatalf("without a store: %v", m)
	}
	closed.send(`{"type":"design.list","id":"x"}`)
	for m := closed.recv(); ; m = closed.recv() {
		if m["id"] == "x" {
			if m["type"] != "error" || m["message"] != "Malformed message" {
				t.Fatalf("%v", m)
			}
			break
		}
	}
}

func toJSON(v any) string { b, _ := json.Marshal(v); return string(b) }

func TestOnlyAnOwnerSeesDesignData(t *testing.T) {
	phone := peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes})
	e, p, _ := designServer(t, phone)
	if _, err := e.db.Exec(`INSERT INTO designs (id, origin_host_id, title, content_rev, created_at, updated_at) VALUES ('0194b3a0-0000-7000-8000-000000000001', 'h1', 'Secret', 1, 1, 1)`); err != nil {
		t.Fatal(err)
	}
	p.send(`{"type":"hello","id":"h","clientId":"c","protocolVersion":3,"caps":["design.v1"]}`)
	if m := p.recv(); strings.Contains(toJSON(m["caps"]), "design.v1") {
		t.Fatalf("offered to a phone: %v", m)
	}
	for _, raw := range []string{`{"type":"design.list","id":"1"}`, `{"type":"design.get","id":"2","designId":"0194b3a0-0000-7000-8000-000000000001"}`} {
		p.send(raw)
		m := p.answer(strings.Split(raw, `"`)[7])
		if m["type"] != "error" || m["code"] != "scope_denied" || strings.Contains(toJSON(m), "Secret") {
			t.Errorf("%s: %v", raw, m)
		}
	}
}

func TestSavingAPageFromChatSurvivesDeletingItsFileAndARestart(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	html := "<!doctype html><h1>Kyoto</h1>\n<p>é</p>"
	page := render("a2", "call_7", "Kyoto travel guide", html, true)

	ack := p.design("i1", map[string]any{"type": "design.import", "agentId": "a2", "callId": "call_7"})
	id, _ := ack["designId"].(string)
	if ack["type"] != "ack" || id == "" || ack["contentRev"] != 1.0 || ack["catalogVersion"] == nil {
		t.Fatalf("%v", ack)
	}
	if m := p.changed(); m["designId"] != id || m["contentRev"] != 1.0 || m["catalogVersion"] != ack["catalogVersion"] {
		t.Fatalf("the change follows its ack: %v", m)
	}
	if again := p.design("i2", map[string]any{"type": "design.import", "agentId": "a2", "callId": "call_7"}); again["designId"] != id {
		t.Fatalf("second import: %v", again)
	}
	if err := os.Remove(page); err != nil {
		t.Fatal(err)
	}
	if again := p.design("i3", map[string]any{"type": "design.import", "agentId": "a2", "callId": "call_7"}); again["designId"] != id {
		t.Fatalf("import after the file is gone: %v", again)
	}

	if err := e.db.Close(); err != nil {
		t.Fatal(err)
	}
	_, p2, _ := designServerAt(t, peer.OwnerOf(1), e.path, e.project)
	helloWith(p2, proto.CapDesign)
	got := p2.design("g", map[string]any{"type": "design.get", "designId": id})
	doc, _ := base64.StdEncoding.DecodeString(got["document"].(string))
	d, _ := got["design"].(map[string]any)
	if got["type"] != "design.get" || string(doc) != html || d["title"] != "Kyoto travel guide" || d["contentRev"] != 1.0 || d["projectId"] == nil || d["folderId"] != nil {
		t.Fatalf("after restart: %v", got)
	}
}

func TestAnImportRefusesWhatIsNotAPageOfThatChatInAProject(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	render("a2", "good", "Good", "<p>ok</p>", true)
	render("a2", "failed", "Failed", "<p>no</p>", false)
	render("a3", "other", "Other chat", "<p>x</p>", true)
	render("a2", "big", "Big", strings.Repeat("a", design.MaxDocument+1), true)
	render("a2", "exact", "Exact", strings.Repeat("a", design.MaxDocument), true)
	render("a2", "bin", "Bin", "\xff\xfe\x00", true)

	for id, tc := range map[string]struct{ agent, call, code string }{
		"unknown call":    {"a2", "nope", proto.CodeDesignNoPage},
		"failed call":     {"a2", "failed", proto.CodeDesignNoPage},
		"another chat":    {"a2", "other", proto.CodeDesignNoPage},
		"unknown chat":    {"zz", "good", proto.CodeDesignNoPage},
		"over the budget": {"a2", "big", proto.CodeDesignTooLarge},
		"not text":        {"a2", "bin", proto.CodeDesignInvalid},
		"empty ids":       {"", "", proto.CodeDesignInvalid},
	} {
		m := p.design(id, map[string]any{"type": "design.import", "agentId": tc.agent, "callId": tc.call})
		if m["type"] != "error" || m["code"] != tc.code {
			t.Errorf("%s: %v", id, m)
		}
	}
	if m := p.design("exact", map[string]any{"type": "design.import", "agentId": "a2", "callId": "exact"}); m["type"] != "ack" {
		t.Errorf("a page of exactly 512 KiB: %v", m)
	}
	if page, _ := e.store.List(""); len(page.Designs) != 1 {
		t.Fatalf("refused imports left %d designs", len(page.Designs))
	}
}

func TestAChatOutsideEveryProjectCantBeSavedFrom(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	render("a2", "c1", "Page", "<p>x</p>", true)
	e.db.Exec(`DELETE FROM projects`)
	if m := p.design("i", map[string]any{"type": "design.import", "agentId": "a2", "callId": "c1"}); m["type"] != "error" || m["code"] != proto.CodeDesignNoProject {
		t.Fatalf("%v", m)
	}
}

func TestAChatWhoseFolderIsInNoProjectCantBeSavedFromEvenWithARealPage(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	render("a1", "c1", "Page", "<p>x</p>", true)
	if m := p.design("i", map[string]any{"type": "design.import", "agentId": "a1", "callId": "c1"}); m["type"] != "error" || m["code"] != proto.CodeDesignNoProject {
		t.Fatalf("%v", m)
	}
	if page, _ := e.store.List(""); len(page.Designs) != 0 {
		t.Fatal("a design was made outside every project")
	}
}

func TestADocumentOf512KiBSavesOverTheSocketAndOneByteMoreIsTooLarge(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	p.ws.SetReadLimit(2 << 20)
	render("a2", "c1", "Page", "<p>1</p>", true)
	id := p.design("i", map[string]any{"type": "design.import", "agentId": "a2", "callId": "c1"})["designId"]
	save := func(rev int, n int) map[string]any {
		return p.design("s", map[string]any{"type": "design.save", "designId": id, "expectedContentRev": rev, "document": base64.StdEncoding.EncodeToString([]byte(strings.Repeat("<", n)))})
	}
	if m := save(1, design.MaxDocument+1); m["type"] != "error" || m["code"] != proto.CodeDesignTooLarge {
		t.Fatalf("%v", m)
	}
	if m := save(1, design.MaxDocument); m["type"] != "ack" || m["contentRev"] != 2.0 || m["designId"] != id {
		t.Fatalf("%v", m)
	}
	var kind, ref, host string
	if err := e.db.QueryRow(`SELECT author_kind, author_ref, host_id FROM design_revisions WHERE design_id = ? AND rev = 2`, id).Scan(&kind, &ref, &host); err != nil {
		t.Fatal(err)
	}
	if kind != "user" || ref != "owner:h1" || host != "h1" {
		t.Fatalf("the revision is by %s %q on %q: its author must not depend on the connection", kind, ref, host)
	}
	got := p.design("g", map[string]any{"type": "design.get", "designId": id})
	if doc, _ := base64.StdEncoding.DecodeString(got["document"].(string)); len(doc) != design.MaxDocument {
		t.Fatalf("read back %d bytes (%v)", len(doc), got["type"])
	}
}

func TestDesignRefusalsCarryTheirCodes(t *testing.T) {
	_, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	render("a2", "c1", "Page", "<p>1</p>", true)
	id := p.design("i", map[string]any{"type": "design.import", "agentId": "a2", "callId": "c1"})["designId"].(string)
	version := p.design("l", map[string]any{"type": "design.list"})["catalogVersion"].(float64)
	gone := "0194b3a0-0000-7000-8000-000000000999"
	create := "0194b3a0-0000-7000-8000-0000000000f1"
	for name, tc := range map[string]struct {
		msg  map[string]any
		code string
	}{
		"stale save":     {map[string]any{"type": "design.save", "designId": id, "expectedContentRev": 9, "document": b64("<p>")}, proto.CodeDesignConflict},
		"unknown design": {map[string]any{"type": "design.get", "designId": gone}, proto.CodeDesignNotFound},
		"bad id":         {map[string]any{"type": "design.get", "designId": "x"}, proto.CodeDesignInvalid},
		"stale catalog":  {map[string]any{"type": "design.folder.create", "createId": create, "name": "A", "expectedCatalogVersion": version - 1}, proto.CodeDesignConflict},
		"reserved name":  {map[string]any{"type": "design.folder.create", "createId": create, "name": " unfiled ", "expectedCatalogVersion": version}, proto.CodeDesignInvalid},
		"blank name":     {map[string]any{"type": "design.folder.create", "createId": create, "name": "  ", "expectedCatalogVersion": version}, proto.CodeDesignInvalid},
		"missing member": {map[string]any{"type": "design.folder.create", "createId": create, "name": "A", "expectedCatalogVersion": version, "designIds": []string{id, gone}}, proto.CodeDesignNotFound},
		"missing folder": {map[string]any{"type": "design.move", "designIds": []string{id}, "folderId": create, "expectedCatalogVersion": version}, proto.CodeDesignNotFound},
		"empty batch":    {map[string]any{"type": "design.move", "designIds": []string{}, "folderId": nil, "expectedCatalogVersion": version}, proto.CodeDesignInvalid},
		"stale cursor":   {map[string]any{"type": "design.list", "cursor": "MDoweDE"}, proto.CodeDesignInvalid},
		"rename unknown": {map[string]any{"type": "design.folder.rename", "folderId": create, "name": "A", "expectedCatalogVersion": version}, proto.CodeDesignNotFound},
		"delete unknown": {map[string]any{"type": "design.folder.delete", "folderId": create, "expectedCatalogVersion": version}, proto.CodeDesignNotFound},
	} {
		if m := p.design("x", tc.msg); m["type"] != "error" || m["code"] != tc.code {
			t.Errorf("%s: %v", name, m)
		}
	}
	p.send(`{"type":"design.move","id":"m","designIds":["` + id + `"],"expectedCatalogVersion":1}`)
	if m := p.answer("m"); m["type"] != "error" || m["message"] != "Malformed message" || m["code"] != nil {
		t.Errorf("a move with no folderId: %v", m)
	}
	if m := p.design("l2", map[string]any{"type": "design.list"}); m["catalogVersion"] != version {
		t.Errorf("a refusal moved the version: %v", m)
	}
}

func TestFolderVerbsOverTheSocketAckWithTheirIdsAndNullFilesDesigns(t *testing.T) {
	_, p, render := designServer(t, peer.OwnerOf(1))
	helloWith(p, proto.CapDesign)
	render("a2", "c1", "Kyoto", "<p>1</p>", true)
	id := p.design("i", map[string]any{"type": "design.import", "agentId": "a2", "callId": "c1"})["designId"].(string)
	version := func() float64 {
		return p.design("v", map[string]any{"type": "design.list"})["catalogVersion"].(float64)
	}
	folder := "0194b3a0-0000-7000-8000-0000000000f1"

	ack := p.design("c", map[string]any{"type": "design.folder.create", "createId": folder, "name": "Summer", "expectedCatalogVersion": version(), "designIds": []string{id}})
	if ack["type"] != "ack" || ack["folderId"] != folder || ack["catalogVersion"] == nil || ack["designId"] != nil {
		t.Fatalf("%v", ack)
	}
	list := p.design("l", map[string]any{"type": "design.list"})
	designs, folders := list["designs"].([]any), list["folders"].([]any)
	if len(folders) != 1 || folders[0].(map[string]any)["name"] != "Summer" || designs[0].(map[string]any)["folderId"] != folder || list["nextCursor"] != nil {
		t.Fatalf("%v", list)
	}
	if m := p.design("r", map[string]any{"type": "design.folder.rename", "folderId": folder, "name": "Summer 2027", "expectedCatalogVersion": version()}); m["type"] != "ack" || m["folderId"] != folder {
		t.Fatalf("%v", m)
	}
	if m := p.design("m", map[string]any{"type": "design.move", "designIds": []string{id}, "folderId": nil, "expectedCatalogVersion": version()}); m["type"] != "ack" || m["catalogVersion"] == nil {
		t.Fatalf("%v", m)
	}
	list = p.design("l", map[string]any{"type": "design.list"})
	if list["designs"].([]any)[0].(map[string]any)["folderId"] != nil {
		t.Fatalf("not filed: %v", list)
	}
	if m := p.design("d", map[string]any{"type": "design.folder.delete", "folderId": folder, "expectedCatalogVersion": version()}); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if list := p.design("l", map[string]any{"type": "design.list"}); len(list["folders"].([]any)) != 0 || len(list["designs"].([]any)) != 1 {
		t.Fatalf("%v", list)
	}
}

func TestASecondOwnerHearsEveryCommittedChangeAndNothingFromARefusedOne(t *testing.T) {
	e, first, render := designServer(t, peer.OwnerOf(1))
	helloWith(first, proto.CapDesign)
	second := &phone{t: t, url: first.url}
	ws, _, err := second.dial(nil)
	if err != nil {
		t.Fatal(err)
	}
	second.ws = ws
	helloWith(second, proto.CapDesign)

	render("a2", "c1", "Kyoto", "<p>1</p>", true)
	id := first.design("i", map[string]any{"type": "design.import", "agentId": "a2", "callId": "c1"})["designId"].(string)
	first.design("bad", map[string]any{"type": "design.save", "designId": id, "expectedContentRev": 5, "document": b64("<p>")})
	if m := first.design("s", map[string]any{"type": "design.save", "designId": id, "expectedContentRev": 1, "document": b64("<p>2</p>")}); m["contentRev"] != 2.0 {
		t.Fatalf("%v", m)
	}
	if m := second.changed(); m["designId"] != id || m["contentRev"] != 1.0 {
		t.Fatalf("import: %v", m)
	}
	m := second.changed()
	page, _ := e.store.List("")
	if m["designId"] != id || m["contentRev"] != 2.0 || m["catalogVersion"] != float64(page.CatalogVersion) {
		t.Fatalf("save: %v", m)
	}
	if _, ok := m["document"]; ok {
		t.Fatal("design.changed carried a document")
	}
}

func TestAnUnexpectedDesignErrorSendsAGenericMessageAndLogsTheDetail(t *testing.T) {
	var logged strings.Builder
	log.SetOutput(&logged)
	t.Cleanup(func() { log.SetOutput(os.Stderr) })
	secret := errors.New("write failed: <html><body>private page</body></html>")
	got := designError("m1", fmt.Errorf("saving: %w", secret))
	if got.ID != "m1" || got.Code != "" || strings.Contains(got.Message, "private") || strings.Contains(got.Message, "<html>") || got.Message == "" {
		t.Fatalf("sent %+v", got)
	}
	if !strings.Contains(logged.String(), "write failed") {
		t.Fatalf("detail not logged: %q", logged.String())
	}
	if known := designError("m2", design.ErrConflict); known.Code != proto.CodeDesignConflict || known.Message != design.ErrConflict.Error() {
		t.Fatalf("a known error lost its code or message: %+v", known)
	}
}
