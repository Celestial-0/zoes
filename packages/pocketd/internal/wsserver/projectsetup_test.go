package wsserver

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/devices"
	"pocketd/internal/peer"
	"pocketd/internal/projectsetup"
	"pocketd/internal/proto"
)

func remoteRepo(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	env := append(os.Environ(), "GIT_CONFIG_GLOBAL="+os.DevNull, "GIT_CONFIG_NOSYSTEM=1", "GIT_AUTHOR_NAME=t", "GIT_AUTHOR_EMAIL=t@example.com", "GIT_COMMITTER_NAME=t", "GIT_COMMITTER_EMAIL=t@example.com")
	for _, args := range [][]string{{"init", "-q", "-b", "main", "work"}, {"-C", "work", "commit", "-q", "--allow-empty", "-m", "one"}, {"clone", "-q", "--bare", "work", "remote.git"}} {
		cmd := exec.Command("git", args...)
		cmd.Dir, cmd.Env = root, env
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
	return filepath.Join(root, "remote.git")
}

func withSetup(t *testing.T) func(*Server) {
	t.Helper()
	config := filepath.Join(t.TempDir(), "gitconfig")
	if err := os.WriteFile(config, []byte("[url \"file:///\"]\n\tinsteadOf = https://fixture.invalid/\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	return func(s *Server) {
		s.Registry = openRegistry(t, t.TempDir())
		s.Setup = projectsetup.New(s.Registry, func() []string {
			return append(os.Environ(), "GIT_CONFIG_GLOBAL="+config, "GIT_CONFIG_NOSYSTEM=1")
		})
	}
}

func TestAnOwnerSetsAProjectUpAndHearsEachStepThenTheNewProject(t *testing.T) {
	var s *Server
	opt := withSetup(t)
	_, _, p := local(t, peer.OwnerOf(1), opt, func(srv *Server) { s = srv })
	helloWith(p, proto.CapProjectSetup)
	dest := filepath.Join(t.TempDir(), "proj")
	p.send(`{"type":"project.setup","id":"a1","requestId":"r1","origin":` + q("https://fixture.invalid"+remoteRepo(t)) + `,"path":` + q(dest) + `}`)
	if m := p.recv(); m["type"] != "ack" || m["id"] != "a1" {
		t.Fatalf("%v", m)
	}
	var steps []string
	var done map[string]any
	for done == nil {
		m := p.recv()
		if m["requestId"] != "r1" || m["id"] != nil {
			t.Fatalf("a push without the request's id: %v", m)
		}
		switch m["type"] {
		case "project.setup.progress":
			steps = append(steps, m["step"].(string)+":"+m["state"].(string))
		case "project.setup.done":
			done = m
		default:
			t.Fatalf("%v", m)
		}
	}
	if len(steps) != 9 || steps[3] != "connect:now" || steps[8] != "checkout:done" {
		t.Fatalf("%v", steps)
	}
	got := s.Registry.Load()
	if len(got.Projects) != 1 || got.Projects[0] != dest || done["path"] != dest || done["projectId"] != got.Repos[dest].ID {
		t.Fatalf("registry %+v, reply %v", got, done)
	}
}

func TestACancelOfASetupThatIsNotRunningIsAnswered(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), withSetup(t))
	helloWith(p, proto.CapProjectSetup)
	p.send(`{"type":"project.setup.cancel","id":"c1","requestId":"nothing"}`)
	if m := p.recv(); m["type"] != "ack" || m["id"] != "c1" {
		t.Fatalf("%v", m)
	}
}

func TestSetupVerbsNeedTheCapAndTheOwner(t *testing.T) {
	phone := peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes})
	for name, c := range map[string]struct {
		who  peer.Principal
		caps []string
	}{"no cap": {peer.OwnerOf(1), nil}, "a phone": {phone, []string{proto.CapProjectSetup}}} {
		_, _, p := local(t, c.who, withSetup(t))
		helloWith(p, c.caps...)
		p.send(`{"type":"project.setup","id":"a1","requestId":"r1","origin":"file:///x","path":"/tmp/never-made"}`)
		m := p.recv()
		if m["type"] != "error" || m["id"] != "a1" {
			t.Errorf("%s: %v", name, m)
		}
		if _, err := os.Stat("/tmp/never-made"); err == nil {
			t.Errorf("%s: made a folder", name)
		}
	}
}

func TestAnOwnerChecksARemoteAndHearsTheAccessWithoutAnythingBeingMade(t *testing.T) {
	var s *Server
	_, _, p := local(t, peer.OwnerOf(1), withSetup(t), func(srv *Server) { s = srv })
	helloWith(p, proto.CapProjectSetupCheck)
	p.send(`{"type":"project.setup.check","id":"c1","requestId":"r1","origin":` + q("https://fixture.invalid"+remoteRepo(t)) + `}`)
	if m := p.recv(); m["type"] != "ack" || m["id"] != "c1" {
		t.Fatalf("%v", m)
	}
	m := p.recv()
	if m["type"] != "project.setup.checked" || m["requestId"] != "r1" || m["access"] != "ok" || m["reason"] != "" || m["id"] != nil {
		t.Fatalf("%v", m)
	}
	if n := len(s.Registry.Load().Projects); n != 0 {
		t.Fatalf("%d projects listed", n)
	}
}

func TestACheckOfAnUnreadableRemoteSaysWhyInOneLine(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), withSetup(t))
	helloWith(p, proto.CapProjectSetupCheck)
	p.send(`{"type":"project.setup.check","id":"c1","requestId":"r1","origin":"https://fixture.invalid/nowhere/none.git"}`)
	p.recv()
	m := p.recv()
	if m["access"] != "other" || m["reason"] == "" || strings.Contains(m["reason"].(string), "\n") {
		t.Fatalf("%v", m)
	}
}

func TestACheckNeedsItsOwnCapAndTheOwner(t *testing.T) {
	phone := peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes})
	for name, c := range map[string]struct {
		who  peer.Principal
		caps []string
	}{
		"no cap":             {peer.OwnerOf(1), nil},
		"only the setup cap": {peer.OwnerOf(1), []string{proto.CapProjectSetup}},
		"a phone":            {phone, []string{proto.CapProjectSetupCheck}},
	} {
		_, _, p := local(t, c.who, withSetup(t))
		helloWith(p, c.caps...)
		p.send(`{"type":"project.setup.check","id":"a1","requestId":"r1","origin":"https://fixture.invalid/x.git"}`)
		if m := p.recv(); m["type"] != "error" || m["id"] != "a1" {
			t.Errorf("%s: %v", name, m)
		}
	}
}

func TestASetupWithFilesNeedsTheFilesCap(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), withSetup(t))
	helloWith(p, proto.CapProjectSetup)
	dest := filepath.Join(t.TempDir(), "never-made")
	p.send(`{"type":"project.setup","id":"a1","requestId":"r1","origin":"file:///x","path":` + q(dest) + `,"files":"/tmp/x"}`)
	if m := p.recv(); m["type"] != "error" || m["id"] != "a1" {
		t.Fatalf("%v", m)
	}
	if _, err := os.Stat(dest); err == nil {
		t.Fatal("made a folder")
	}
}

func TestASetupCopiesTheFilesItWasGivenBeforeItIsDone(t *testing.T) {
	opt := withSetup(t)
	shared := t.TempDir()
	_, _, p := local(t, peer.OwnerOf(1), opt, func(s *Server) { s.Setup.Shared = shared })
	helloWith(p, proto.CapProjectSetup, proto.CapProjectSetupFiles)
	staged := filepath.Join(shared, "handoff", "r1.files")
	if err := os.MkdirAll(staged, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(staged, ".env"), []byte("KEY=1"), 0o600); err != nil {
		t.Fatal(err)
	}
	dest := filepath.Join(t.TempDir(), "proj")
	p.send(`{"type":"project.setup","id":"a1","requestId":"r1","origin":` + q("https://fixture.invalid"+remoteRepo(t)) + `,"path":` + q(dest) + `,"files":` + q(staged) + `}`)
	for m := p.recv(); m["type"] != "project.setup.done"; m = p.recv() {
		if m["type"] == "project.setup.failed" {
			t.Fatalf("%v", m)
		}
	}
	if b, _ := os.ReadFile(filepath.Join(dest, ".env")); string(b) != "KEY=1" {
		t.Fatalf(".env = %q", b)
	}
	if _, err := os.Stat(staged); !os.IsNotExist(err) {
		t.Fatalf("the staged folder is still there: %v", err)
	}
}

func withIgnored(t *testing.T, tree string) func(*Server) {
	return func(s *Server) {
		s.Registry = openRegistry(t, t.TempDir())
		if err := s.Registry.AddProject(tree, nil); err != nil {
			t.Fatal(err)
		}
		s.Ignored = func(got string) ([]proto.IgnoredFile, error) {
			if got != tree {
				t.Errorf("listed %s", got)
			}
			return []proto.IgnoredFile{{Path: ".env", Size: 5}}, nil
		}
	}
}

func TestAnOwnerListsTheIgnoredFilesOfAProjectAndTheReplyCarriesTheRequestID(t *testing.T) {
	tree := remoteWork(t)
	_, _, p := local(t, peer.OwnerOf(1), withIgnored(t, tree))
	helloWith(p, proto.CapProjectIgnored)
	p.send(`{"type":"project.ignored.list","id":"i1","path":` + q(tree) + `}`)
	m := p.recv()
	files, _ := m["files"].([]any)
	if m["type"] != "project.ignored" || m["id"] != "i1" || len(files) != 1 || files[0].(map[string]any)["path"] != ".env" || files[0].(map[string]any)["size"] != float64(5) {
		t.Fatalf("%v", m)
	}
}

func TestTheIgnoredListRefusesAFolderThatIsNotARegisteredProject(t *testing.T) {
	tree := remoteWork(t)
	_, _, p := local(t, peer.OwnerOf(1), withIgnored(t, tree))
	helloWith(p, proto.CapProjectIgnored)
	for _, path := range []string{t.TempDir(), "relative", tree + "/../x"} {
		p.send(`{"type":"project.ignored.list","id":"i1","path":` + q(path) + `}`)
		if m := p.recv(); m["type"] != "error" || m["id"] != "i1" {
			t.Errorf("%s: %v", path, m)
		}
	}
}

func TestTheIgnoredListNeedsItsCapAndTheOwner(t *testing.T) {
	tree := remoteWork(t)
	phone := peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes})
	for name, c := range map[string]struct {
		who  peer.Principal
		caps []string
	}{"no cap": {peer.OwnerOf(1), nil}, "a phone": {phone, []string{proto.CapProjectIgnored}}} {
		_, _, p := local(t, c.who, withIgnored(t, tree))
		helloWith(p, c.caps...)
		p.send(`{"type":"project.ignored.list","id":"i1","path":` + q(tree) + `}`)
		if m := p.recv(); m["type"] != "error" || m["id"] != "i1" {
			t.Errorf("%s: %v", name, m)
		}
	}
}

func remoteWork(t *testing.T) string {
	t.Helper()
	tree := filepath.Join(t.TempDir(), "work")
	cmd := exec.Command("git", "init", "-q", tree)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("%v\n%s", err, out)
	}
	return tree
}
