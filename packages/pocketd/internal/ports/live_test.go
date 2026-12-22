//go:build darwin || linux

package ports

import (
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/proc"
	"pocketd/internal/proto"
)

func TestMain(m *testing.M) {
	if os.Getenv("PORTS_TEST_SERVE") != "" {
		if os.Getenv("PORTS_TEST_DETACH") != "" {
			if _, err := syscall.Setsid(); err != nil {
				os.Exit(1)
			}
		}
		if dir := os.Getenv("PORTS_TEST_DIR"); dir != "" {
			if err := os.Chdir(dir); err != nil {
				os.Exit(1)
			}
		}
		l, err := net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			os.Exit(1)
		}
		fmt.Println(l.Addr().(*net.TCPAddr).Port, os.Getpid())
		time.Sleep(time.Minute)
		os.Exit(0)
	}
	os.Exit(m.Run())
}

// serve starts a server of its own process group under this test, which stands for a Terminal's shell.
func serve(t *testing.T, env ...string) (*exec.Cmd, int) {
	t.Helper()
	cmd := exec.Command(os.Args[0])
	cmd.Env = append(append(os.Environ(), "PORTS_TEST_SERVE=1"), env...)
	cmd.Dir = t.TempDir()
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	out, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { cmd.Process.Kill() })
	var port int
	if _, err := fmt.Fscan(out, &port); err != nil {
		t.Fatal(err)
	}
	return cmd, port
}

func TestAServerUnderATerminalIsListedThenStopped(t *testing.T) {
	before := time.Now().Unix()
	cmd, port := serve(t)
	exited := make(chan struct{})
	go func() { cmd.Wait(); close(exited) }()
	roots := func() map[int]string { return map[int]string{os.Getpid(): "t1"} }
	m := NewMonitor(roots)

	found := m.List()
	i := slices.IndexFunc(found, func(p proto.Port) bool { return p.Port == port })
	if i < 0 {
		t.Fatalf("port %d not in %+v", port, found)
	}
	p := found[i]
	if p.Pid != cmd.Process.Pid || p.Pgid != cmd.Process.Pid || p.Address != "127.0.0.1" || p.TerminalID != "t1" ||
		len(p.Argv) == 0 || p.Argv[0] != os.Args[0] || p.StartedAt < before-2 || p.StartedAt > time.Now().Unix()+1 {
		t.Fatalf("port = %+v", p)
	}
	if want, _ := os.Stat(cmd.Dir); !sameDir(t, p.Cwd, want) {
		t.Fatalf("cwd = %s, want %s", p.Cwd, cmd.Dir)
	}

	if m.Stop(os.Getpid() + 1<<20) {
		t.Fatal("stopped a pid that listens on nothing")
	}
	if !m.Stop(cmd.Process.Pid) {
		t.Fatal("didn't stop the listener")
	}
	select {
	case <-exited:
	case <-time.After(5 * time.Second):
		t.Fatal("the server is still running")
	}
}

func sameDir(t *testing.T, path string, want os.FileInfo) bool {
	t.Helper()
	got, err := os.Stat(path)
	return err == nil && os.SameFile(got, want)
}

// orphan starts a listener through a short-lived shell. The outer shell stays
// alive as a Terminal would after its agent's command returned.
func orphan(t *testing.T, env ...string) (root, port int) {
	t.Helper()
	cmd := exec.Command("sh", "-c", `sh -c '"$0" &' "$0"; exec 1>&-; read hold`, os.Args[0])
	cmd.Env = append([]string{"PATH=/bin:/usr/bin", "PORTS_TEST_SERVE=1"}, env...)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	in, err := cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	out, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { in.Close(); cmd.Wait() })
	var pid int
	if _, err := fmt.Fscan(out, &port, &pid); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { syscall.Kill(pid, syscall.SIGKILL) })
	deadline := time.Now().Add(5 * time.Second)
	for {
		table, err := proc.Table()
		if err != nil {
			t.Fatal(err)
		}
		if slices.ContainsFunc(table, func(p proc.Entry) bool { return p.Pid == pid && p.OrphanSid != 0 }) {
			return cmd.Process.Pid, port
		}
		if time.Now().After(deadline) {
			t.Fatalf("listener %d was not adopted", pid)
		}
		time.Sleep(10 * time.Millisecond)
	}
}

func TestListFindsAnAgentsAdoptedServerOnlyForItsLiveTerminal(t *testing.T) {
	root, port := orphan(t)
	detachedRoot, detached := orphan(t, "PORTS_TEST_DETACH=1", "POCKETD_PTY=t2", fmt.Sprint("POCKETD_PARENT=", os.Getpid()))
	_, unrelated := orphan(t, "PORTS_TEST_DETACH=1", "POCKETD_PTY=t1", "POCKETD_PARENT=1")
	_, stale := orphan(t, "PORTS_TEST_DETACH=1", "POCKETD_PTY=closed", fmt.Sprint("POCKETD_PARENT=", os.Getpid()))
	roots := map[int]string{root: "t1", detachedRoot: "t2"}
	m := NewMonitor(func() map[int]string { return roots })
	got := m.List()
	seen := map[int]string{}
	for _, p := range got {
		seen[p.Port] = p.TerminalID
	}
	if seen[port] != "t1" || seen[detached] != "t2" || seen[unrelated] != "" || seen[stale] != "" {
		t.Fatalf("got %v, want session %d and detached %d, excluding unrelated %d and stale %d", seen, port, detached, unrelated, stale)
	}
	delete(roots, detachedRoot)
	if got = m.List(); len(got) != 1 || got[0].Port != port {
		t.Fatalf("after terminal closed: %v", got)
	}
}

func TestStopInEndsOnlyTheServersTerminalsLeftInTheFolder(t *testing.T) {
	dir, _ := filepath.EvalSymlinks(t.TempDir())
	inside, beside := filepath.Join(dir, "tree", "web"), filepath.Join(dir, "tree-2")
	for _, d := range []string{inside, beside} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	at := func(dir string, env ...string) (root, port int) {
		return orphan(t, append(env, "PORTS_TEST_DETACH=1", "PORTS_TEST_DIR="+dir)...)
	}
	_, left := at(inside, "POCKETD_PARENT=1")
	_, unmarked := at(inside)
	_, elsewhere := at(beside, "POCKETD_PARENT=1")
	live, port := serve(t, "POCKETD_PARENT=1", "PORTS_TEST_DIR="+inside)

	m := NewMonitor(func() map[int]string { return map[int]string{live.Process.Pid: "t1"} })
	m.StopIn(filepath.Join(dir, "tree"))

	for p, want := range map[int]bool{left: false, unmarked: true, elsewhere: true, port: true} {
		c, err := net.Dial("tcp", fmt.Sprint("127.0.0.1:", p))
		if err == nil {
			c.Close()
		}
		if (err == nil) != want {
			t.Errorf("port %d of left %d, unmarked %d, elsewhere %d, live %d: serving %v, want %v", p, left, unmarked, elsewhere, port, err == nil, want)
		}
	}
}

// The shell created by orphan is a live session leader, but isn't itself a
// Terminal root. The adopted listener can still prove which Terminal started it.
func TestAdoptedServerInAnotherLiveSessionNeedsBothInheritedMarkers(t *testing.T) {
	root, _ := orphan(t)
	holder := fmt.Sprint("POCKETD_PARENT=", os.Getpid())
	_, valid := orphan(t, "POCKETD_PTY=t1", holder)
	_, wrongHolder := orphan(t, "POCKETD_PTY=t1", "POCKETD_PARENT=1")
	_, wrongTerminal := orphan(t, "POCKETD_PTY=other", holder)
	m := NewMonitor(func() map[int]string { return map[int]string{root: "t1"} })
	got, err := Scan(m.roots())
	if err != nil {
		t.Fatal(err)
	}
	seen := map[int]string{}
	for _, p := range got {
		seen[p.Port] = p.TerminalID
	}
	if seen[valid] != "t1" || seen[wrongHolder] != "" || seen[wrongTerminal] != "" {
		t.Fatalf("got %v, want %d without %d or %d", seen, valid, wrongHolder, wrongTerminal)
	}

	trusted, err := m.Fresh()
	if err != nil || slices.ContainsFunc(trusted, func(p proto.Port) bool { return p.Port == valid }) {
		t.Fatalf("environment alone authorized a tunnel: %v, %v", trusted, err)
	}
	for _, p := range got {
		if p.Port == valid && m.Stop(p.Pid) {
			t.Fatal("environment alone authorized Stop")
		}
	}
}

func TestAServerOutsideEveryTerminalCanBeDialledButNotStopped(t *testing.T) {
	cmd, port := serve(t)
	m := NewMonitor(func() map[int]string { return map[int]string{} })
	held := func(ports []proto.Port) bool {
		return slices.ContainsFunc(ports, func(p proto.Port) bool { return p.Port == port && p.Pid == cmd.Process.Pid })
	}
	dialable, err := m.Dialable(port)
	if err != nil || !held(dialable) {
		t.Fatalf("port %d not dialable: %v, %v", port, dialable, err)
	}
	if fresh, _ := m.Fresh(); held(fresh) {
		t.Fatal("a server outside the Terminals was listed as theirs")
	}
	if m.Stop(cmd.Process.Pid) {
		t.Fatal("stopped a server outside the Terminals")
	}
}

func TestPocketdsOwnListenersAreNotDialable(t *testing.T) {
	own, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer own.Close()
	dialable, err := NewMonitor(func() map[int]string { return nil }).Dialable(own.Addr().(*net.TCPAddr).Port)
	if err != nil {
		t.Fatal(err)
	}
	if slices.ContainsFunc(dialable, func(p proto.Port) bool { return p.Port == own.Addr().(*net.TCPAddr).Port }) {
		t.Fatal("pocketd's own listener is dialable")
	}
}
