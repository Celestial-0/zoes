//go:build unix

package hostop

import (
	"context"
	"os"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestRunsTimeoutEndsWhatTheCommandStarted(t *testing.T) {
	_, out, _, _ := Run(context.Background(), os.Environ(), t.TempDir(), []string{"sh", "-c", "sleep 60 & echo $!; wait"}, nil, 300*time.Millisecond)
	waitGone(t, out)
}

func TestRunsCancelEndsWhatTheCommandStarted(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	_, out, _, _ := Run(ctx, os.Environ(), t.TempDir(), []string{"sh", "-c", "sleep 60 & echo $!; wait"}, nil, 0)
	waitGone(t, out)
}

func waitGone(t *testing.T, out []byte) {
	t.Helper()
	pid, err := strconv.Atoi(strings.TrimSpace(string(out)))
	if err != nil {
		t.Fatalf("no pid in %q", out)
	}
	for deadline := time.Now().Add(2 * time.Second); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
		if syscall.Kill(pid, 0) != nil {
			return
		}
	}
	syscall.Kill(pid, syscall.SIGKILL)
	t.Fatalf("child %d still running", pid)
}

func TestRunsTimeoutEndsAChildThatHoldsTheOutputAfterTheCommandExits(t *testing.T) {
	for _, exit := range []string{"0", "1"} {
		code, out, _, err := Run(context.Background(), os.Environ(), t.TempDir(), []string{"sh", "-c", "sleep 60 & echo $!; exit " + exit}, nil, 300*time.Millisecond)
		if err != nil || code != -1 {
			t.Errorf("exit %s: %d %v", exit, code, err)
		}
		waitGone(t, out)
	}
}
