//go:build unix

package e2e

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"pocketd/internal/machine"
	"strings"
	"testing"
	"time"
)

func create(p *Phone, requestID string, spec map[string]any) {
	p.Send(map[string]any{"type": "agent.create", "id": "c-" + requestID, "requestId": requestID, "spec": spec})
}

func gitOut(t *testing.T, dir string, args ...string) string {
	t.Helper()
	out, err := exec.Command("git", append([]string{"-C", dir}, args...)...).CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func inRepo(h *Harness, extra map[string]any) map[string]any {
	spec := map[string]any{"project": h.Repo, "checkout": map[string]any{"worktree": h.Repo}, "provider": "claude", "access": "ask", "plan": false}
	for k, v := range extra {
		spec[k] = v
	}
	return spec
}

func reply(p *Phone, types ...string) Message {
	return p.WaitFor(strings.Join(types, " or "), func(m Message) bool {
		for _, t := range types {
			if m.Type == t && strings.HasPrefix(m.ID, "c-") {
				return true
			}
		}
		return false
	})
}

func TestAnOwnerCreateInANewWorktreeRunsSetupThenTheAgent(t *testing.T) {
	h := Start(t, launchReady("echo setting up"))
	o := h.Owner()
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "calm-otter"}}, "prompt": "hello"}))
	c := reply(o, "agent.creating", "error")
	if c.Type != "agent.creating" || !c.Setup || !strings.HasSuffix(c.Cwd, "/wt/calm-otter") {
		t.Fatalf("got %s", c.Raw)
	}
	o.WaitFor("the agent step", func(m Message) bool { return m.Type == "agent.progress" && m.Step == "agent" })
	done := reply(o, "agent.created", "error")
	if done.Type != "agent.created" || done.TerminalID != c.TerminalID || done.AgentID == "" {
		t.Fatalf("got %s", done.Raw)
	}
	h.WaitScreen(c.TerminalID, "setting up")
	h.WaitScreen(c.TerminalID, "echo: hello")
}

func TestABogusModelFailsWithoutWaiting(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner()
	start := time.Now()
	create(o, "r1", inRepo(h, map[string]any{"model": "bogus"}))
	reply(o, "agent.creating")
	e := reply(o, "agent.created", "error")
	if e.Type != "error" || e.Code != "spawn_failed" || e.Message != "The agent exited 1" || !strings.Contains(e.Detail, "fake claude: unknown model bogus") {
		t.Fatalf("got %s", e.Raw)
	}
	if took := time.Since(start); took > 2*time.Second {
		t.Fatalf("took %v", took)
	}
}

func TestABogusModelFailsTheFirstChatTurnWithoutWaiting(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner()
	start := time.Now()
	create(o, "r1", inRepo(h, map[string]any{"model": "bogus", "prompt": "hi", "chat": true}))
	done := reply(o, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	o.WaitFor("the failed turn", func(m Message) bool { return m.Type == "agent.update" && m.Agent.ID == done.AgentID && m.Agent.Failed })
	if took := time.Since(start); took > 3*time.Second {
		t.Fatalf("took %v", took)
	}
}

func TestASetupFailureIsSpawnFailed(t *testing.T) {
	h := Start(t, launchReady("echo npm ERR! missing script: setup; false"))
	o := h.Owner()
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "broken"}}}))
	e := reply(o, "agent.created", "error")
	if e.Code != "spawn_failed" || e.Message != "Setup exited 1" || !strings.Contains(e.Detail, "missing script") {
		t.Fatalf("got %s", e.Raw)
	}
}

func TestPhoneCreateIsRefusedWithoutTheCap(t *testing.T) {
	h := Start(t, launchReady(""))
	p := h.Paired()
	create(p, "r1", inRepo(h, nil))
	e := reply(p, "agent.creating", "error")
	if e.Code != "access_not_allowed" || e.Message != "Update Pocket on your "+machine.Word+"." {
		t.Fatalf("got %s", e.Raw)
	}
}

func TestPocketdConfigSetGoesThroughTheRunningPocketd(t *testing.T) {
	h := Start(t, launchReady(""))
	if out, code := h.Pocketd("config", "set", "phone.maxAccess", "auto"); code != 0 || out != "phone.maxAccess = auto\n" {
		t.Fatalf("exit %d: %q", code, out)
	}
	if out, code := h.Pocketd("config", "set", "phone.maxAccess", "settings"); code != 1 || !strings.Contains(out, "pocketd: phone.maxAccess is ask, edits, auto or full") {
		t.Fatalf("exit %d: %q", code, out)
	}
	o := h.Owner()
	o.Send(map[string]any{"type": "agent.providers", "id": "c-p"})
	got := reply(o, "agent.providers")
	if got.MaxAccess != "full" || got.PhoneMaxAccess != "full" {
		t.Fatalf("got %s", got.Raw)
	}
}

func TestThePhoneStartsAnAgentOnAnyAccess(t *testing.T) {
	h := Start(t, launchReady(""))
	p := h.Paired("launch.v1")
	for i, access := range []string{"auto", "full"} {
		create(p, fmt.Sprintf("r%d", i), inRepo(h, map[string]any{"access": access, "prompt": "hi"}))
		if c := reply(p, "agent.creating", "error"); c.Type != "agent.creating" {
			t.Fatalf("%s: got %s", access, c.Raw)
		}
		if done := reply(p, "agent.created", "error"); done.Type != "agent.created" {
			t.Fatalf("%s: got %s", access, done.Raw)
		}
	}
}

func TestAPhoneCreateInAFreshWorktreeOfATrustedProjectReachesWorking(t *testing.T) {
	h := Start(t, launchReady("echo setting up"))
	p := h.Paired("launch.v1")
	create(p, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "from-phone"}}, "prompt": "hello"}))
	c := reply(p, "agent.creating", "error")
	if c.Type != "agent.creating" || !c.Setup {
		t.Fatalf("got %s", c.Raw)
	}
	done := reply(p, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	p.Send(map[string]any{"type": "agent.view", "id": "v", "agentIds": []string{done.AgentID}})
	h.WaitScreen(c.TerminalID, "echo: hello")
}

func TestAPhoneCreateInAnUntrustedProjectIsRefused(t *testing.T) {
	h := Start(t, launchReady(""))
	os.Remove(filepath.Join(h.ClaudeDir, ".claude.json"))
	p := h.Paired("launch.v1")
	create(p, "r1", inRepo(h, nil))
	if e := reply(p, "agent.creating", "error"); e.Code != "folder_not_trusted" {
		t.Fatalf("got %s", e.Raw)
	}
}

func TestAnAutoNamedWorktreeTakesItsNamesFromThePrompt(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner("names.v1")
	o.WaitFor("the names snapshot", func(m Message) bool { return m.Type == "worktree.names" })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "hello", "autoName": true}}, "prompt": "hello"}))
	c := reply(o, "agent.creating", "error")
	if c.Type != "agent.creating" {
		t.Fatalf("got %s", c.Raw)
	}
	o.WaitAll("the worktree's name, the session's name and the renamed branch",
		func(m Message) bool { return m.Type == "worktree.names" && m.Names[c.Cwd] == "Say hello" },
		func(m Message) bool { return m.Type == "agent.update" && m.Agent.Title == "Say hello" },
		func(m Message) bool { return m.Type == "agent.update" && m.Agent.Branch == "say-hello" })
}

func TestAnAutoNamedFolderTakesItsNameFromThePromptAndKeepsItsBranch(t *testing.T) {
	h := Start(t, launchReady(""))
	branch := gitOut(t, h.Repo, "branch", "--show-current")
	o := h.Owner("names.v1")
	o.WaitFor("the names snapshot", func(m Message) bool { return m.Type == "worktree.names" })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"worktree": h.Repo, "autoName": true}, "prompt": "hello"}))
	if c := reply(o, "agent.creating", "error"); c.Type != "agent.creating" {
		t.Fatalf("got %s", c.Raw)
	}
	o.WaitAll("the folder's name and the session's name",
		func(m Message) bool { return m.Type == "worktree.names" && m.Names[h.Repo] == "Say hello" },
		func(m Message) bool { return m.Type == "agent.update" && m.Agent.Title == "Say hello" })
	if got := gitOut(t, h.Repo, "branch", "--show-current"); got != branch {
		t.Fatalf("branch %s, want %s", got, branch)
	}
}

func TestANewLocalTakesItsNameFromTheFirstPrompt(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner("locals.v1")
	o.Send(map[string]any{"type": "local.create", "id": "l", "localId": "local-1", "project": h.Repo, "name": "Local 2"})
	o.WaitFor("the placeholder", func(m Message) bool { return m.Type == "local.list" && strings.Contains(m.Raw, `"name":"Local 2"`) })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"local": "local-1"}, "prompt": "hello"}))
	if c := reply(o, "agent.creating", "error"); c.Type != "agent.creating" {
		t.Fatalf("got %s", c.Raw)
	}
	o.WaitFor("the Local's name", func(m Message) bool { return m.Type == "local.list" && strings.Contains(m.Raw, `"name":"Say hello"`) })
}

// waitTimelinePrompt waits for prompt in the agent's timeline, which retitling reads: the transcript reaches it after the
// screen and the turn's end do.
func waitTimelinePrompt(p *Phone, agentID, prompt string) {
	p.t.Helper()
	for i := range 100 {
		id := fmt.Sprintf("tl-%d", i)
		p.Send(map[string]any{"type": "agent.timeline", "id": id, "agentId": agentID})
		page := p.WaitFor("the timeline", func(m Message) bool { return m.Type == "agent.timeline" && m.ID == id })
		if strings.Contains(page.Raw, `"kind":"user"`) && strings.Contains(page.Raw, `"text":"`+prompt+`"`) {
			return
		}
		time.Sleep(100 * time.Millisecond)
	}
	p.t.Fatalf("the timeline never had %q", prompt)
}

func TestRegeneratingATitleRenamesTheSessionAndTheWorktreeTheUserNamed(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner("names.v1")
	o.WaitFor("the names snapshot", func(m Message) bool { return m.Type == "worktree.names" })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "from-phone"}}, "prompt": "hello"}))
	c := reply(o, "agent.creating", "error")
	done := reply(o, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	// The fake names every session "Say hello": the first prompt's name lands first, and retitling can't change it.
	o.WaitFor("the session's name", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.ID == done.AgentID && m.Agent.Title == "Say hello"
	})
	waitTimelinePrompt(o, done.AgentID, "hello")
	o.Send(map[string]any{"type": "worktree.rename", "id": "n", "path": c.Cwd, "title": "Mine"})
	o.WaitFor("the user's name", func(m Message) bool { return m.Type == "worktree.names" && m.Names[c.Cwd] == "Mine" })
	o.Send(map[string]any{"type": "agent.retitle", "id": "rt", "agentId": done.AgentID})
	o.WaitAll("the worktree's new name and the ack",
		func(m Message) bool { return m.Type == "worktree.names" && m.Names[c.Cwd] == "Say hello" },
		func(m Message) bool { return m.Type == "ack" && m.ID == "rt" })
}

func TestRegeneratingATitleRenamesTheLocalItRunsIn(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner("locals.v1")
	o.Send(map[string]any{"type": "local.create", "id": "l", "localId": "local-1", "project": h.Repo, "name": "Local 2"})
	o.WaitFor("the placeholder", func(m Message) bool { return m.Type == "local.list" && strings.Contains(m.Raw, `"name":"Local 2"`) })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"local": "local-1"}, "prompt": "hello"}))
	reply(o, "agent.creating", "error")
	done := reply(o, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	// The fake names every session "Say hello": the first prompt's name lands first, and retitling can't change it.
	o.WaitFor("the session's name", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.ID == done.AgentID && m.Agent.Title == "Say hello"
	})
	waitTimelinePrompt(o, done.AgentID, "hello")
	o.Send(map[string]any{"type": "local.rename", "id": "n", "localId": "local-1", "title": "Mine"})
	o.WaitFor("the user's name", func(m Message) bool { return m.Type == "local.list" && strings.Contains(m.Raw, `"name":"Mine"`) })
	o.Send(map[string]any{"type": "agent.retitle", "id": "rt", "agentId": done.AgentID})
	o.WaitAll("the Local's new name and the ack",
		func(m Message) bool { return m.Type == "local.list" && strings.Contains(m.Raw, `"name":"Say hello"`) },
		func(m Message) bool { return m.Type == "ack" && m.ID == "rt" })
}

func TestAPhoneThatCantRenameTheWorktreeRegeneratesOnlyTheSessionsTitle(t *testing.T) {
	h := Start(t, launchReady(""))
	o := h.Owner("names.v1")
	o.WaitFor("the names snapshot", func(m Message) bool { return m.Type == "worktree.names" })
	create(o, "r1", inRepo(h, map[string]any{"checkout": map[string]any{"new": map[string]any{"name": "from-phone"}}, "prompt": "hello"}))
	c := reply(o, "agent.creating", "error")
	done := reply(o, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	// The fake names every session "Say hello": the first prompt's name lands first, and retitling can't change it.
	o.WaitFor("the session's name", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.ID == done.AgentID && m.Agent.Title == "Say hello"
	})
	waitTimelinePrompt(o, done.AgentID, "hello")
	o.Send(map[string]any{"type": "worktree.rename", "id": "n", "path": c.Cwd, "title": "Mine"})
	o.WaitFor("the user's name", func(m Message) bool { return m.Type == "worktree.names" && m.Names[c.Cwd] == "Mine" })
	p := h.Paired("names.v1")
	p.Send(map[string]any{"type": "agent.retitle", "id": "rt", "agentId": done.AgentID})
	if r := p.WaitFor("the reply", func(m Message) bool { return m.ID == "rt" }); r.Type != "ack" {
		t.Fatalf("got %s", r.Raw)
	}
	o.Send(map[string]any{"type": "worktree.rename", "id": "n2", "path": h.Repo, "title": "Probe"})
	later := o.WaitFor("a later names snapshot", func(m Message) bool { return m.Type == "worktree.names" && m.Names[h.Repo] == "Probe" })
	if got := later.Names[c.Cwd]; got != "Mine" {
		t.Fatalf("worktree renamed to %q", got)
	}
}
