//go:build unix

package proc

import (
	"os/exec"
	"slices"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

// A process's start time is read the same every time and sits at its real start, so it can tell a reused pid apart.
func TestAProcessStartTimeIsStableAndNamesThatProcess(t *testing.T) {
	before := time.Now().UnixMilli()
	cmd := exec.Command("sleep", "30")
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	pid := cmd.Process.Pid
	first, err := Started(pid)
	if err != nil {
		t.Fatal(err)
	}
	if after := time.Now().UnixMilli(); first < before-1000 || first > after+1000 {
		t.Fatalf("started %d, want between %d and %d", first, before, after)
	}
	if again, err := Started(pid); err != nil || again != first {
		t.Fatalf("read again: %d, %v; want %d", again, err, first)
	}
	cmd.Process.Kill()
	cmd.Wait()
	if _, err := Started(pid); err == nil {
		t.Fatal("a reaped process still has a start time")
	}
}

// A Terminal's tree holds what its shell ran in the shell's own group, as a shell without job control runs it: a
// chat's claude under `pocketd pipe`.
func TestATreeHoldsWhatTheShellRanInItsOwnGroup(t *testing.T) {
	cmd := exec.Command("sh", "-c", "sleep 30 & echo $!; wait")
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	out, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { EndSession(cmd.Process.Pid, 0); cmd.Wait() }()
	line := make([]byte, 32)
	n, err := out.Read(line)
	if err != nil {
		t.Fatal(err)
	}
	child, err := strconv.Atoi(strings.TrimSpace(string(line[:n])))
	if err != nil {
		t.Fatal(err)
	}
	tree, err := Tree(cmd.Process.Pid)
	if err != nil || !slices.Contains(tree, cmd.Process.Pid) || !slices.Contains(tree, child) {
		t.Fatalf("tree of %d = %v, %v; want it and its child %d", cmd.Process.Pid, tree, err, child)
	}
}
