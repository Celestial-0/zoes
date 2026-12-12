package main

import (
	"encoding/json"
	"os/exec"
	"strings"
	"testing"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
)

func hookInput(t *testing.T, cwd, command string) []byte {
	t.Helper()
	in, _ := json.Marshal(map[string]string{"command": command})
	b, err := json.Marshal(bots.Call{Tool: "Bash", Cwd: cwd, Input: in, SessionID: "s1", PermissionMode: "bypassPermissions"})
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func decision(t *testing.T, out []byte) (string, string) {
	t.Helper()
	if len(out) == 0 {
		return "", ""
	}
	var o struct {
		HookSpecificOutput struct{ PermissionDecision, PermissionDecisionReason string }
	}
	if err := json.Unmarshal(out, &o); err != nil {
		t.Fatalf("%s: %v", out, err)
	}
	return o.HookSpecificOutput.PermissionDecision, o.HookSpecificOutput.PermissionDecisionReason
}

func worker(git bots.Git) bots.Session {
	return bots.Session{Run: &botstore.Run{ID: "run_w", Kind: botstore.KindWorker, EffectiveMode: "full"}, Bot: &botstore.Bot{ID: "bot_d", Name: "Dev"}, Git: git}
}

// The guard keeps a deadline well inside the hook's timeout, since claude runs the tool unchecked past it.
func TestTheGuardsDeadlineIsWellInsideTheHooksTimeout(t *testing.T) {
	if guardDeadline > bots.HookTimeout/3 {
		t.Fatalf("deadline %v, hook timeout %v", guardDeadline, bots.HookTimeout)
	}
}

// A guard that hasn't decided by its deadline denies the call and tells the bot to split the command.
func TestAGuardPastItsDeadlineDeniesAndSaysToSplitTheCommand(t *testing.T) {
	slow := bots.Git{
		Branch: func(string) string { return "feature" },
		Tag: func(_, name string) (bool, bool) {
			time.Sleep(50 * time.Millisecond)
			return false, true
		},
	}
	var command strings.Builder
	for i := range 200 {
		command.WriteString("git push origin feature-" + string(rune('a'+i%26)) + strings.Repeat("x", i) + "\n")
	}
	start := time.Now()
	d, why := decision(t, answer(hookInput(t, "/w", command.String()), func() bots.Session { return worker(slow) }, 200*time.Millisecond))
	if took := time.Since(start); took > time.Second {
		t.Errorf("answered after %v", took)
	}
	if d != "deny" || !strings.Contains(why, "Split the command") {
		t.Fatalf("%q: %s", d, why)
	}
}

// The 200-push script that used to outrun the hook's timeout is denied within the guard's deadline.
func TestTwoHundredPushesBeforeAWriteAreDeniedWithinTheDeadline(t *testing.T) {
	repo := t.TempDir()
	if out, err := exec.Command("git", "-C", repo, "init", "-q", "-b", "feature").CombinedOutput(); err != nil {
		t.Fatal(string(out))
	}
	command := strings.Repeat("false && git push origin feature\n", 200) + "touch escaped"
	start := time.Now()
	d, why := decision(t, answer(hookInput(t, repo, command), func() bots.Session { return bots.Session{Git: bots.LocalGit} }, guardDeadline))
	if took := time.Since(start); took > guardDeadline+time.Second {
		t.Errorf("answered after %v", took)
	}
	if d != "deny" {
		t.Fatalf("%q: %s", d, why)
	}
}

// A normal push of a feature branch still passes within the deadline.
func TestAPushOfAFeatureBranchPassesWithinTheDeadline(t *testing.T) {
	git := bots.Git{Branch: func(string) string { return "feature" }, Tag: func(string, string) (bool, bool) { return false, true }}
	if d, why := decision(t, answer(hookInput(t, "/w", "git push -u origin feature"), func() bots.Session { return worker(git) }, guardDeadline)); d != "" {
		t.Fatalf("%q: %s", d, why)
	}
}
