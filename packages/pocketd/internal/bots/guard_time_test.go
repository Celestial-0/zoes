package bots

import (
	"encoding/json"
	"os/exec"
	"strings"
	"testing"
	"time"
)

// A script that names the same ref hundreds of times asks git about it once: each question is a git process, and
// a guard that runs past the hook's timeout lets claude run the tool unchecked.
func TestAScriptThatPushesTheSameRefManyTimesAsksGitOnceAboutIt(t *testing.T) {
	var branches, pushes, tags int
	git := Git{
		Branch:   func(string) string { branches++; return "feature" },
		PushesTo: func(string, string) string { pushes++; return "feature" },
		Tag:      func(string, string) (bool, bool) { tags++; return false, true },
	}
	command := strings.Repeat("git push origin feature\ngit push\n", 200)
	if why := Guard(Call{Tool: "Bash", Input: bash(command), Cwd: "/w"}, bound(git)); why != "" {
		t.Fatalf("denied: %s", why)
	}
	if branches != 1 || pushes != 1 || tags != 1 {
		t.Fatalf("asked git for the branch %d times, where it pushes %d times, about the tag %d times; want once each", branches, pushes, tags)
	}
}

// Two hundred pushes of one ref in front of a write are checked against the real git in well under the guard's
// deadline, and the write is still denied to a session no bot run is bound to.
func TestTwoHundredPushesOfOneRefAreCheckedQuickly(t *testing.T) {
	repo := t.TempDir()
	if out, err := exec.Command("git", "-C", repo, "init", "-q", "-b", "feature").CombinedOutput(); err != nil {
		t.Fatal(string(out))
	}
	command := strings.Repeat("false && git push origin feature\n", 200) + "touch escaped"
	in, _ := json.Marshal(map[string]string{"command": command})
	start := time.Now()
	d, why := Decide(Call{Tool: "Bash", Cwd: repo, Input: in, SessionID: "s1", PermissionMode: "default"}, Session{Git: LocalGit})
	if took := time.Since(start); took > 2*time.Second {
		t.Errorf("took %v, want under 2s", took)
	}
	if d != "deny" {
		t.Errorf("decision %q (%s), want deny", d, why)
	}
}

// A normal push of a feature branch still passes.
func TestAPushOfAFeatureBranchStillPasses(t *testing.T) {
	if why := Guard(Call{Tool: "Bash", Input: bash("git push -u origin feature"), Cwd: "/w"}, bound(on("feature"))); why != "" {
		t.Fatalf("denied: %s", why)
	}
}
