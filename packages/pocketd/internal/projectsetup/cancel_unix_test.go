//go:build unix

package projectsetup

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/proto"
)

func alive(pid int) bool { return syscall.Kill(pid, 0) == nil }

func pidIn(file string) (int, bool) {
	for range 500 {
		if raw, err := os.ReadFile(file); err == nil {
			if pid, err := strconv.Atoi(strings.TrimSpace(string(raw))); err == nil {
				return pid, true
			}
		}
		time.Sleep(10 * time.Millisecond)
	}
	return 0, false
}

func TestACancelWhileGitIsWaitingOnTheNetworkKillsEverythingItStarted(t *testing.T) {
	dir := t.TempDir()
	script := filepath.Join(dir, "slow-ssh")
	write(t, script, "#!/bin/sh\necho $$ > "+dir+"/ssh.pid\nsleep 60 &\necho $! > "+dir+"/sleep.pid\nwait\n")
	if err := os.Chmod(script, 0o755); err != nil {
		t.Fatal(err)
	}
	r := newRig(t, "")
	r.m.Env = func() []string { return append(hermetic(os.DevNull), "GIT_SSH_COMMAND="+script) }
	dest := filepath.Join(t.TempDir(), "proj")
	go func() {
		pidIn(filepath.Join(dir, "sleep.pid"))
		r.m.Cancel("s1")
	}()
	start := time.Now()
	msgs := r.run(Request{ID: "s1", Origin: "ssh://git@example.com/o/r.git", Path: dest})
	last[proto.SetupCancelled](t, msgs)
	if time.Since(start) > 20*time.Second {
		t.Fatalf("the cancel took %s", time.Since(start))
	}
	for _, name := range []string{"ssh.pid", "sleep.pid"} {
		pid, ok := pidIn(filepath.Join(dir, name))
		if !ok {
			t.Fatalf("%s was never written", name)
		}
		for range 100 {
			if !alive(pid) {
				break
			}
			time.Sleep(10 * time.Millisecond)
		}
		if alive(pid) {
			t.Errorf("%s (%d) is still running", name, pid)
			syscall.Kill(pid, syscall.SIGKILL)
		}
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("the half-made folder is still there: %v", err)
	}
}
