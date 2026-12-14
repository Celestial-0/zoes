//go:build unix

package e2e

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/ops"
)

func TestExecsTimeoutOrADroppedClientEndsWhatTheCommandStarted(t *testing.T) {
	h := Start(t, launchReady(""))
	started := func(c *ops.Conn, name string, timeoutMs int) int {
		t.Helper()
		file := filepath.Join(h.Home, name)
		c.Send(ops.Msg{Op: "exec", Cwd: h.Home, Argv: []string{"sh", "-c", "sleep 60 & echo $! > " + file + "; wait"}, TimeoutMs: timeoutMs})
		for deadline := time.Now().Add(10 * time.Second); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
			if b, err := os.ReadFile(file); err == nil && strings.HasSuffix(string(b), "\n") {
				pid, _ := strconv.Atoi(strings.TrimSpace(string(b)))
				return pid
			}
		}
		t.Fatalf("%s never started", name)
		return 0
	}
	gone := func(pid int) {
		t.Helper()
		for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
			if syscall.Kill(pid, 0) != nil {
				return
			}
		}
		syscall.Kill(pid, syscall.SIGKILL)
		t.Fatalf("child %d still running", pid)
	}

	c := h.Ops()
	timed := started(c, "timed", 300)
	if r, err := c.Recv(); err != nil || r.Ev != "exec" || r.Code != -1 {
		t.Fatalf("%+v %v", r, err)
	}
	gone(timed)

	dropped := h.Ops()
	pid := started(dropped, "dropped", 0)
	dropped.Close()
	gone(pid)
}
