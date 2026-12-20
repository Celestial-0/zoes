package wsserver

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/devices"
	"pocketd/internal/fsview"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/timeline"
)

// withFiles serves fs.v1 over a registered git project holding a.rs; it
// returns the project's path and where uploads land.
func withFiles(t *testing.T) (func(*Server), string, string) {
	base, _ := filepath.EvalSymlinks(t.TempDir())
	root := filepath.Join(base, "app")
	os.MkdirAll(filepath.Join(root, "src"), 0o755)
	os.WriteFile(filepath.Join(root, "src", "a.rs"), []byte("fn a() {}\n"), 0o644)
	if out, err := exec.Command("git", "init", "-q", root).CombinedOutput(); err != nil {
		t.Fatal(err, string(out))
	}
	desktop := filepath.Join(base, "desktop.json")
	raw, _ := json.Marshal(registry.File{Projects: []string{root}})
	os.WriteFile(desktop, raw, 0o644)
	attachments := filepath.Join(base, "home", "attachments")
	files := &fsview.Service{Registry: openRegistry(t, filepath.Dir(desktop)), Env: os.Environ, Attachments: attachments}
	return func(s *Server) { s.Files = files }, root, attachments
}

func TestAPhoneListsReadsAndSearchesATree(t *testing.T) {
	files, root, _ := withFiles(t)
	_, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)

	p.send(`{"type":"fs.list","id":"l","tree":` + q(root) + `,"dir":""}`)
	m := p.recv()
	entries, _ := m["entries"].([]any)
	if m["type"] != "fs.list" || m["id"] != "l" || m["tree"] != root || len(entries) != 1 || entries[0].(map[string]any)["git"] != "?" {
		t.Fatalf("%v", m)
	}
	p.send(`{"type":"fs.read","id":"r","tree":` + q(root) + `,"path":"src/a.rs"}`)
	if m := p.recv(); m["type"] != "fs.read" || m["id"] != "r" || m["kind"] != "text" || m["text"] != "fn a() {}\n" || m["language"] != "rust" {
		t.Fatalf("%v", m)
	}
	p.send(`{"type":"fs.search","id":"s","tree":` + q(root) + `,"query":"ars"}`)
	if m := p.recv(); m["type"] != "fs.search" || m["id"] != "s" || len(m["paths"].([]any)) != 1 {
		t.Fatalf("%v", m)
	}
}

func TestAPhoneCantReachOutsideARegisteredTree(t *testing.T) {
	files, root, _ := withFiles(t)
	_, _, p := local(t, peer.OwnerOf(1), files)
	helloWith(p, proto.CapFiles)
	for raw, code := range map[string]string{
		`{"type":"fs.list","id":"1","tree":"/etc","dir":""}`:                            proto.CodeNotATree,
		`{"type":"fs.list","id":"2","tree":` + q(root) + `,"dir":".."}`:                 proto.CodeOutsideTree,
		`{"type":"fs.read","id":"3","tree":` + q(root) + `,"path":"../desktop.json"}`:   proto.CodeOutsideTree,
		`{"type":"fs.search","id":"4","tree":` + q(filepath.Dir(root)) + `,"query":""}`: proto.CodeNotATree,
	} {
		p.send(raw)
		if m := p.recv(); m["type"] != "error" || m["code"] != code {
			t.Errorf("%s: %v", raw, m)
		}
	}
}

func chunk(id string, index int, data []byte, last bool) string {
	raw, _ := json.Marshal(map[string]any{"type": "attach.put", "id": id, "uploadId": "u1", "name": "shot.png", "index": index,
		"data": base64.StdEncoding.EncodeToString(data), "last": last})
	return string(raw)
}

func TestAnImageUploadsInChunksAndLandsUnderAttachments(t *testing.T) {
	files, _, attachments := withFiles(t)
	_, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)
	image := []byte("\x89PNG\r\n\x1a\nIHDR and the rest")
	p.send(chunk("c0", 0, image[:12], false))
	if m := p.recv(); m["type"] != "ack" || m["id"] != "c0" {
		t.Fatalf("%v", m)
	}
	p.send(chunk("c1", 1, image[12:], true))
	m := p.recv()
	want := filepath.Join(attachments, "u1.png")
	if m["type"] != "attach.done" || m["id"] != "c1" || m["uploadId"] != "u1" || m["path"] != want {
		t.Fatalf("%v", m)
	}
	if got, _ := os.ReadFile(want); string(got) != string(image) {
		t.Fatalf("%q", got)
	}
}

func TestAnUploadLeftPartWayIsDroppedWithItsPartFile(t *testing.T) {
	was := uploadIdle
	uploadIdle = 100 * time.Millisecond
	t.Cleanup(func() { uploadIdle = was })
	files, _, attachments := withFiles(t)
	_, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)
	image := []byte("\x89PNG\r\n\x1a\nIHDR and the rest")
	p.send(chunk("c0", 0, image[:12], false))
	p.recv()
	parts := func() []string { m, _ := filepath.Glob(filepath.Join(attachments, "*.part")); return m }
	if len(parts()) != 1 {
		t.Fatalf("part files %v", parts())
	}
	for deadline := time.Now().Add(5 * time.Second); len(parts()) > 0; time.Sleep(10 * time.Millisecond) {
		if time.Now().After(deadline) {
			t.Fatalf("the part file stayed: %v", parts())
		}
	}
	p.send(chunk("c1", 1, image[12:], true))
	if m := p.recv(); m["id"] != "c1" || m["code"] != proto.CodeAttachInvalid {
		t.Fatalf("%v", m)
	}
}

func TestAnUploadThatIsntAnImageOrSkipsAChunkIsInvalid(t *testing.T) {
	files, _, _ := withFiles(t)
	_, _, p := local(t, peer.OwnerOf(1), files)
	helloWith(p, proto.CapFiles)
	for _, raw := range []string{chunk("a", 0, []byte("plain text"), true), chunk("b", 3, []byte("x"), false)} {
		p.send(raw)
		if m := p.recv(); m["code"] != proto.CodeAttachInvalid {
			t.Errorf("%s: %v", raw, m)
		}
	}
}

func TestAnObservingPeerMayBrowseButNotUpload(t *testing.T) {
	files, _, _ := withFiles(t)
	_, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: []peer.Scope{peer.Observe}}), files)
	helloWith(p, proto.CapFiles)
	p.send(chunk("a", 0, []byte("\x89PNG\r\n\x1a\n"), true))
	if m := p.recv(); m["code"] != proto.CodeScopeDenied {
		t.Fatalf("%v", m)
	}
}

// stuckFiles lists nothing until release closes.
type stuckFiles struct {
	FileService
	release chan struct{}
}

func (s stuckFiles) List(ctx context.Context, tree, dir string) ([]proto.FsEntry, error) {
	<-s.release
	return nil, nil
}

func TestSlowFileRequestsDontHoldUpTheConnsOtherMessages(t *testing.T) {
	files, _, _ := withFiles(t)
	var real Server
	files(&real)
	stuck := stuckFiles{real.Files, make(chan struct{})}
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) { s.Files = stuck })
	helloWith(p, proto.CapFiles)
	for range fsReads + 2 {
		p.send(`{"type":"fs.list","id":"l","tree":"/x","dir":""}`)
	}
	p.send(chunk("a", 0, []byte("plain text"), true))
	if m := p.recv(); m["code"] != proto.CodeAttachInvalid {
		t.Fatalf("%v", m)
	}
	close(stuck.release)
	for range fsReads + 2 {
		if m := p.recv(); m["type"] != "fs.list" {
			t.Fatalf("%v", m)
		}
	}
}

func TestAPhoneReadsAnImageOutsideItsTreesOnlyWhenTheReplyEmbedsIt(t *testing.T) {
	files, root, _ := withFiles(t)
	dir := t.TempDir()
	png := []byte("\x89PNG\r\n\x1a\nshot")
	for _, name := range []string{"sunset.png", "shot one.png", "shot two.png", "a(1).png", "linked.png", "other.png"} {
		os.WriteFile(filepath.Join(dir, name), png, 0o644)
	}
	os.WriteFile(filepath.Join(dir, "notes.txt"), []byte("secret"), 0o644)
	reg, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)
	a, _ := reg.Get("a1")
	reply := "Here it is:\n\n![sunset](" + filepath.Join(dir, "sunset.png") + ")\n\n![shot](<" + filepath.Join(dir, "shot one.png") + ">)\n\n" +
		"![paren](" + filepath.Join(dir, "a(1).png") + ")\n\n![two](" + strings.ReplaceAll(filepath.Join(dir, "shot two.png"), " ", "%20") + ")\n\n[notes](" + filepath.Join(dir, "notes.txt") + ") [linked](" +
		filepath.Join(dir, "linked.png") + ")"
	a.Timeline.Apply(timeline.Event{Kind: "assistant_text", Text: reply}, 1)

	read := func(path, agent string) map[string]any {
		p.send(`{"type":"fs.read","id":"r","tree":` + q(root) + `,"path":` + q(path) + `,"agentId":` + q(agent) + `}`)
		return p.recv()
	}
	for _, name := range []string{"sunset.png", "shot one.png", "shot two.png", "a(1).png"} {
		if m := read(filepath.Join(dir, name), "a1"); m["type"] != "fs.read" || m["kind"] != "image" || m["mime"] != "image/png" || m["tree"] != root {
			t.Errorf("%s: %v", name, m)
		}
	}
	for _, refused := range [][2]string{{"other.png", "a1"}, {"notes.txt", "a1"}, {"linked.png", "a1"}, {"sunset.png", "nobody"}} {
		if m := read(filepath.Join(dir, refused[0]), refused[1]); m["type"] != "error" || m["code"] != proto.CodeOutsideTree {
			t.Errorf("%v: %v", refused, m)
		}
	}
}

func TestAPhoneReadsOnlyThePageRenderedInItsChatOutsideTheTree(t *testing.T) {
	files, root, _ := withFiles(t)
	reg, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)
	a, _ := reg.Get("a1")
	dir := t.TempDir()
	html := "<h1>Sample dashboard</h1>"
	write := func(name string) string {
		path := filepath.Join(dir, name)
		if err := os.WriteFile(path, []byte(html), 0o600); err != nil {
			t.Fatal(err)
		}
		return path
	}
	render := func(name, path string, ok bool) {
		out := `{"path":` + q(path) + `,"title":"Dashboard"}`
		a.Timeline.Apply(timeline.Event{Kind: "tool_start", Name: name, ToolUseID: path, Input: json.RawMessage(`{}`)}, 1)
		a.Timeline.Apply(timeline.Event{Kind: "tool_end", ToolUseID: path, OK: ok, Output: &out}, 2)
	}
	read := func(path, agent string, limit int) map[string]any {
		b, err := json.Marshal(map[string]any{"type": "fs.read", "id": "r", "tree": root, "path": path, "agentId": agent, "max": limit})
		if err != nil {
			t.Fatal(err)
		}
		p.send(string(b))
		return p.recv()
	}
	claude := "mcp__zoes__html_render"
	page := write("landing page.html")
	render(claude, page, true)
	other := write("dashboard.HTM")
	render("zoes.html_render", other, true)
	for _, path := range []string{page, other} {
		if m := read(path, "a1", 2<<20); m["type"] != "fs.read" || m["path"] != path || m["tree"] != root || m["kind"] != "text" || m["text"] != html {
			t.Errorf("page %s: %v", path, m)
		}
	}
	if m := read(page, "a1", 4); m["truncated"] != true || m["text"] != "<h1>" {
		t.Errorf("max: %v", m)
	}

	failed, impostor, notes, link := write("failed.html"), write("other.html"), write("notes.txt"), write("linked.html")
	render(claude, failed, false)
	render("another.html_render", impostor, true)
	render(claude, notes, true)
	a.Timeline.Apply(timeline.Event{Kind: "assistant_text", Text: "![fake](" + link + ")"}, 3)
	for _, tc := range [][2]string{{page, "nobody"}, {page, ""}, {failed, "a1"}, {impostor, "a1"}, {notes, "a1"}, {link, "a1"}, {write("neighbor.html"), "a1"}} {
		if m := read(tc[0], tc[1], 2<<20); m["type"] != "error" || m["code"] != proto.CodeOutsideTree {
			t.Errorf("unexpected access for %v: %v", tc, m)
		}
	}
	if err := os.Remove(page); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(notes, page); err == nil {
		if m := read(page, "a1", 2<<20); m["code"] != proto.CodeOutsideTree {
			t.Errorf("replaced with symlink: %v", m)
		}
	}
}

func TestAPhoneReadsAPageOutsideTheTreeWhenTheReplyLinksIt(t *testing.T) {
	files, root, _ := withFiles(t)
	reg, _, p := local(t, peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), files)
	helloWith(p, proto.CapFiles)
	a, _ := reg.Get("a1")
	dir := t.TempDir()
	html := "<h1>Dashboard</h1>"
	write := func(name string) string {
		path := filepath.Join(dir, name)
		if err := os.WriteFile(path, []byte(html), 0o600); err != nil {
			t.Fatal(err)
		}
		return path
	}
	read := func(path, agent string) map[string]any {
		p.send(`{"type":"fs.read","id":"r","tree":` + q(root) + `,"path":` + q(path) + `,"agentId":` + q(agent) + `}`)
		return p.recv()
	}
	// A shell command wrote these, so no html_render call names them.
	linked, chip := write("painel de estudos.html"), write("report.htm")
	prompted, printed, notes := write("prompted.html"), write("printed.html"), write("notes.txt")
	a.Timeline.Apply(timeline.Event{Kind: "user", Text: "Open [this](" + prompted + ")"}, 1)
	out := "[printed](" + printed + ")"
	a.Timeline.Apply(timeline.Event{Kind: "tool_start", Name: "Bash", ToolUseID: "t1", Input: json.RawMessage(`{"command":"cat README.md"}`)}, 2)
	a.Timeline.Apply(timeline.Event{Kind: "tool_end", ToolUseID: "t1", OK: true, Output: &out}, 3)
	a.Timeline.Apply(timeline.Event{Kind: "assistant_text", Text: "**[Abrir o dashboard](" + strings.ReplaceAll(linked, " ", "%20") + ")**\n\nAlso in `" + chip + "`, with [notes](" + notes + ")."}, 4)

	for _, path := range []string{linked, chip} {
		if m := read(path, "a1"); m["type"] != "fs.read" || m["path"] != path || m["kind"] != "text" || m["text"] != html {
			t.Errorf("%s: %v", path, m)
		}
	}
	for _, refused := range [][2]string{{linked, "nobody"}, {prompted, "a1"}, {printed, "a1"}, {notes, "a1"}, {write("neighbor.html"), "a1"}} {
		if m := read(refused[0], refused[1]); m["type"] != "error" || m["code"] != proto.CodeOutsideTree {
			t.Errorf("unexpected access for %v: %v", refused, m)
		}
	}
	if err := os.Remove(linked); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(notes, linked); err == nil {
		if m := read(linked, "a1"); m["code"] != proto.CodeOutsideTree {
			t.Errorf("replaced with symlink: %v", m)
		}
	}
}
