//go:build unix

package e2e

import (
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/statedb"
)

func moveGit(t *testing.T, dir string, args ...string) {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-C", dir}, args...)...)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git %v: %v %s", args, err, out)
	}
}
func movePair(t *testing.T) (*Harness, *Harness) {
	mac, host := linkedHost(t)
	for _, h := range []*Harness{mac, host} {
		moveGit(t, h.Repo, "remote", "add", "origin", "https://example.invalid/app.git")
	}
	moveGit(t, mac.Repo, "checkout", "-qb", "moving")
	return mac, host
}
func savedMove(p *Phone, id, state string) proto.SessionMove {
	msg := p.WaitFor("move "+state, func(m Message) bool {
		if m.Type != "session.move.update" {
			return false
		}
		var f proto.SessionMoveUpdate
		_ = json.Unmarshal([]byte(m.Raw), &f)
		if f.Move.RequestID == id && f.Move.State == "failed" {
			p.t.Fatalf("move failed: %+v", f.Move)
		}
		return f.Move.RequestID == id && f.Move.State == state
	})
	var f proto.SessionMoveUpdate
	_ = json.Unmarshal([]byte(msg.Raw), &f)
	return f.Move
}
func TestAWaitingMoveFinishesWithNoClientConnected(t *testing.T) {
	mac, _ := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hang")
	phone.WaitFor("working", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.ID == session && m.Agent.Status == "working"
	})
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start-move", "requestId": "wait-move", "agentId": session, "machineId": "devbox", "now": false})
	savedMove(owner, "wait-move", "waiting")
	owner.ws.CloseNow()
	phone.ws.CloseNow()
	// Stopping the turn is independent of the move's requester.
	drive := mac.Owner()
	drive.Send(map[string]any{"type": "agent.interrupt", "id": "stop", "agentId": session})
	drive.WaitFor("stopped", func(m Message) bool { return m.Type == "ack" && m.ID == "stop" })
	drive.ws.CloseNow()
	waitStoredMove(t, mac, "wait-move")
}
func waitStoredMove(t *testing.T, mac *Harness, id string) {
	t.Helper()
	db, err := statedb.OpenReadOnly(mac.Home)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	mac.eventually("clientless move completed", func() bool {
		var state string
		err := db.QueryRow(`SELECT state FROM session_moves WHERE id=?`, id).Scan(&state)
		if err != nil {
			t.Fatal(err)
		}
		if state == "failed" {
			t.Fatal("clientless move failed")
		}
		return state == "moved"
	})
}
func TestAWaitingMoveFromAHostFinishesAfterItsRequesterDisconnects(t *testing.T) {
	mac, host := movePair(t)
	_, session := phoneChat(t, mac)
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "there", "requestId": "there", "agentId": session, "machineId": "devbox", "now": false})
	there := savedMove(owner, "there", "moved")
	native := strings.TrimPrefix(there.NewAgentID, "devbox/")
	drive := host.Owner()
	drive.Prompt(native, "hang")
	drive.WaitFor("working on the host", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.ID == native && m.Agent.Status == "working"
	})
	owner.Send(map[string]any{"type": "session.move", "id": "back", "requestId": "back", "agentId": there.NewAgentID, "machineId": "", "now": false})
	savedMove(owner, "back", "waiting")
	owner.ws.CloseNow()
	drive.Send(map[string]any{"type": "agent.interrupt", "id": "stop", "agentId": native})
	drive.WaitFor("stopped on the host", func(m Message) bool { return m.Type == "ack" && m.ID == "stop" })
	drive.ws.CloseNow()
	waitStoredMove(t, mac, "back")
}

func TestAMoveWaitsForDelegatedTasksAndMoveNowStopsThemToo(t *testing.T) {
	mac, _ := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, `mcp delegate_task {"task":"hang","target":{"environmentId":"devbox"},"isolation":"shared"}`)
	hostTask(mac, phone, session, 1, "working")
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "tasks", "requestId": "tasks", "agentId": session, "machineId": "devbox", "now": false})
	savedMove(owner, "tasks", "waiting")
	time.Sleep(time.Second)
	owner.Send(map[string]any{"type": "session.move.list", "id": "waiting"})
	msg := owner.WaitFor("still waiting for the child", func(m Message) bool { return m.Type == "session.move.list" })
	var list proto.SessionMoveList
	_ = json.Unmarshal([]byte(msg.Raw), &list)
	if len(list.Moves) != 1 || list.Moves[0].State != "waiting" {
		t.Fatal(list)
	}
	owner.Send(map[string]any{"type": "session.move.now", "id": "now", "requestId": "tasks"})
	savedMove(owner, "tasks", "moved")
	hostTask(mac, phone, session, 1, "cancelled")
}

func TestAnIdleSessionMovesItsCodeAndConversationToTheHost(t *testing.T) {
	mac, host := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hello")
	phone.WaitFor("reply", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == session && m.Item.Kind == "result"
	})
	if err := os.WriteFile(mac.Repo+"/move.txt", []byte("carried"), 0600); err != nil {
		t.Fatal(err)
	}
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start-move", "requestId": "idle-move", "agentId": session, "machineId": "devbox", "now": false})
	moved := savedMove(owner, "idle-move", "moved")
	if b, err := os.ReadFile(moved.NewPath + "/move.txt"); err != nil || string(b) != "carried" {
		t.Fatal(string(b), err)
	}
	if _, ok := hostAgent(t, host, moved.NewAgentID); !ok {
		t.Fatal("destination session missing")
	}
	_, native, _ := strings.Cut(moved.NewAgentID, "/")
	reader := host.Owner()
	host.eventually("the destination shows the full conversation", func() bool {
		reader.Send(map[string]any{"type": "agent.timeline", "id": "history", "agentId": native})
		msg := reader.WaitFor("destination history", func(m Message) bool { return m.Type == "agent.timeline" && m.ID == "history" })
		var history proto.AgentTimeline
		_ = json.Unmarshal([]byte(msg.Raw), &history)
		asked, replied := false, false
		for _, it := range history.Items {
			asked = asked || it.Kind == "user" && it.Text == "hello"
			replied = replied || it.Kind == "assistant" && it.Text == "echo: hello"
		}
		return asked && replied
	})

}

func TestAMoveResumesAfterKillingPocketdAtEachStep(t *testing.T) {
	for _, step := range []string{"waiting", "packing", "sending", "opening"} {
		t.Run(step, func(t *testing.T) {
			mac, host := movePair(t)
			phone, session := phoneChat(t, mac)
			phone.Prompt(session, "hello")
			phone.WaitFor("reply", func(m Message) bool {
				return m.Type == "agent.stream" && m.AgentID == session && m.Item.Kind == "result"
			})
			owner := mac.Owner(proto.CapSessionMove)
			owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "resume-move", "agentId": session, "machineId": "devbox", "now": false})
			savedMove(owner, "resume-move", step)
			mac.Stop(os.Kill)
			mac.up()
			watch := mac.Owner(proto.CapHosts, proto.CapSessionMove)
			waitLink(watch, "devbox", proto.LinkOnline, "")
			watch.Send(map[string]any{"type": "session.move.list", "id": "read"})
			var moved proto.SessionMove
			watch.WaitFor("resumed move", func(m Message) bool {
				if m.Type != "session.move.update" && m.Type != "session.move.list" {
					return false
				}
				var list proto.SessionMoveList
				if m.Type == "session.move.list" {
					_ = json.Unmarshal([]byte(m.Raw), &list)
				} else {
					var f proto.SessionMoveUpdate
					_ = json.Unmarshal([]byte(m.Raw), &f)
					list.Moves = []proto.SessionMove{f.Move}
				}
				for _, v := range list.Moves {
					if v.State == "failed" {
						t.Fatalf("%+v", v)
					}
					if v.State == "moved" {
						moved = v
						return true
					}
				}
				return false
			})
			watch.Send(map[string]any{"type": "agent.list", "id": "after-move"})
			msg := watch.WaitFor("source stopped", func(m Message) bool { return m.Type == "agent.list" && m.ID == "after-move" })
			var list proto.AgentList
			_ = json.Unmarshal([]byte(msg.Raw), &list)
			for _, a := range list.Agents {
				if a.ID == session && a.Attached && a.Status != "closed" {
					t.Fatal("source is still live")
				}
			}
			destination := host.Owner()
			msg = destination.WaitFor("destination agents", func(m Message) bool { return m.Type == "agent.list" })
			_ = json.Unmarshal([]byte(msg.Raw), &list)
			live := 0
			for _, a := range list.Agents {
				if a.Cwd == moved.NewPath && a.Attached && a.Status != "closed" {
					live++
				}
			}
			if live != 1 {
				t.Fatalf("destination has %d live sessions", live)
			}
		})
	}
}
func TestMovingBackLeavesTheOldFolderAndContinuesOnThisMachine(t *testing.T) {
	mac, _ := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hello")
	phone.WaitFor("reply", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == session && m.Item.Kind == "result"
	})
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "there", "requestId": "there", "agentId": session, "machineId": "devbox", "now": false})
	there := savedMove(owner, "there", "moved")
	owner.Send(map[string]any{"type": "session.move", "id": "back", "requestId": "back", "agentId": there.NewAgentID, "machineId": "", "now": false})
	back := savedMove(owner, "back", "moved")
	if _, err := os.Stat(there.NewPath); err != nil {
		t.Fatal("old folder lost", err)
	}
	if back.NewPath == mac.Repo || back.NewAgentID == session {
		t.Fatal("old session reused")
	}
	mac.Stop(os.Kill)
	mac.up()
	watch := mac.Owner()
	watch.Send(map[string]any{"type": "agent.list", "id": "restored"})
	watch.WaitFor("moved session restored", func(m Message) bool {
		if m.Type != "agent.list" {
			return false
		}
		var list proto.AgentList
		_ = json.Unmarshal([]byte(m.Raw), &list)
		for _, a := range list.Agents {
			if a.ID == back.NewAgentID {
				return a.Cwd == back.NewPath && a.Status != "closed"
			}
		}
		return false
	})
}

func TestMovingAnAgentsWorktreeKeepsItOutOfAutomaticCleanup(t *testing.T) {
	mac, _ := movePair(t)
	owner := mac.Owner(proto.CapSessionMove, proto.CapLaunch, proto.CapOpen)
	create(owner, "source", inRepo(mac, map[string]any{"chat": true, "checkout": map[string]any{"new": map[string]any{"name": "agent-source", "forAgent": true, "copy": false, "setup": false}}}))
	created := reply(owner, "agent.created", "error")
	if created.Type != "agent.created" {
		t.Fatal(created.Raw)
	}
	mac.WaitScreen(created.TerminalID, "fake claude ready")
	owner.Send(map[string]any{"type": "session.move", "id": "keep", "requestId": "keep", "agentId": created.AgentID, "machineId": "devbox", "now": false})
	moved := savedMove(owner, "keep", "moved")
	if moved.SourcePath == mac.Repo || !moved.CanDelete {
		t.Fatal("the source wasn't a worktree")
	}
	if _, err := os.Stat(moved.SourcePath + "/.git"); err != nil {
		t.Fatal("the old worktree was removed", err)
	}
}

func TestMessagesHeldDuringAWaitingMoveArriveOnceOnTheNewAgent(t *testing.T) {
	mac, host := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hang")
	phone.WaitFor("working", statusOf(session, "working"))
	owner := mac.Owner(proto.CapSessionMove, proto.CapDelivery)
	owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "held-move", "agentId": session, "machineId": "devbox", "now": false})
	savedMove(owner, "held-move", "waiting")
	for range 2 {
		owner.Send(map[string]any{"type": "agent.prompt", "id": "held-one", "agentId": session, "text": "after moving"})
		owner.WaitFor("held ack", func(m Message) bool { return m.Type == "ack" && m.ID == "held-one" })
	}
	owner.Send(map[string]any{"type": "session.move.now", "id": "now", "requestId": "held-move"})
	moved := savedMove(owner, "held-move", "moved")
	mac.Stop(os.Kill)
	mac.up()
	_, theirs, _ := strings.Cut(moved.NewAgentID, "/")
	watch := host.Owner()
	host.eventually("held prompt on destination", func() bool {
		watch.Send(map[string]any{"type": "agent.timeline", "id": "history", "agentId": theirs})
		msg := watch.WaitFor("history", func(m Message) bool { return m.Type == "agent.timeline" && m.ID == "history" })
		var timeline proto.AgentTimeline
		_ = json.Unmarshal([]byte(msg.Raw), &timeline)
		count := 0
		for _, it := range timeline.Items {
			if it.Kind == "user" && it.Text == "after moving" {
				count++
			}
		}
		if count > 1 {
			t.Fatal("held prompt duplicated")
		}
		return count == 1
	})
}
func TestCancellingAWaitingMoveKeepsTheSessionOnItsSource(t *testing.T) {
	mac, _ := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hang")
	phone.WaitFor("working", statusOf(session, "working"))
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "cancel-move", "agentId": session, "machineId": "devbox", "now": false})
	savedMove(owner, "cancel-move", "waiting")
	owner.Send(map[string]any{"type": "session.move.cancel", "id": "cancel", "requestId": "cancel-move"})
	savedMove(owner, "cancel-move", "cancelled")
	owner.Send(map[string]any{"type": "agent.interrupt", "id": "stop", "agentId": session})
	owner.WaitFor("stop", func(m Message) bool { return m.Type == "ack" && m.ID == "stop" })
	phone.Prompt(session, "still here")
	phone.WaitFor("source usable", streamOf(session, "assistant", "echo: still here"))
}

func TestAFailedMoveLeavesTheSourceUsable(t *testing.T) {
	mac, host := movePair(t)
	moveGit(t, host.Repo, "remote", "set-url", "origin", "https://example.invalid/different.git")
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hello")
	phone.WaitFor("reply", streamOf(session, "assistant", "echo: hello"))
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "failed-move", "agentId": session, "machineId": "devbox", "now": false})
	owner.WaitFor("failed move", func(m Message) bool {
		if m.Type != "session.move.update" {
			return false
		}
		var f proto.SessionMoveUpdate
		_ = json.Unmarshal([]byte(m.Raw), &f)
		return f.Move.State == "failed"
	})
	phone.Prompt(session, "still usable")
	phone.WaitFor("source reply", streamOf(session, "assistant", "echo: still usable"))
}
func TestAMoveWaitsForAnOpenQuestionUntilItIsAnswered(t *testing.T) {
	mac, _ := movePair(t)
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "run echo ok")
	ask := phone.WaitFor("permission", func(m Message) bool { return m.Type == "permission.request" })
	var request proto.PermissionRequested
	_ = json.Unmarshal([]byte(ask.Raw), &request)
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "asked-move", "agentId": session, "machineId": "devbox", "now": false})
	savedMove(owner, "asked-move", "waiting")
	owner.Send(map[string]any{"type": "session.move.list", "id": "read"})
	snapshot := owner.WaitFor("still waiting", func(m Message) bool { return m.Type == "session.move.list" })
	var list proto.SessionMoveList
	_ = json.Unmarshal([]byte(snapshot.Raw), &list)
	if len(list.Moves) != 1 || list.Moves[0].State != "waiting" {
		t.Fatal(list)
	}
	phone.Send(map[string]any{"type": "permission.resolve", "id": "answer", "requestId": request.Request.RequestID, "decision": "allow"})
	savedMove(owner, "asked-move", "moved")
}
func TestAnAgentMoveUsesTheMachinePolicyCardAndRecordsWhoAllowedIt(t *testing.T) {
	mac, _ := movePair(t)
	owner := mac.Owner(proto.CapMachinePolicy, proto.CapSessionMove)
	setMachinePolicy(owner, "ask", "edits")
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, `mcp zoes_thread_move {"machineId":"devbox","requestId":"agent-move"}`)
	card := machineCard(owner, "move")
	if card.Machine.MachineName != "devbox" {
		t.Fatal(card)
	}
	answerMachine(owner, card, "allow")
	moved := savedMove(owner, "agent-move", "moved")
	if moved.AskedBy != "agent:"+session || !strings.HasPrefix(moved.AllowedBy, "owner:") {
		t.Fatal(moved)
	}
}

func TestASessionStartedOnTheHostItselfMovesToThisMac(t *testing.T) {
	mac, host := movePair(t)
	moveGit(t, host.Repo, "checkout", "-qb", "from-host")
	_, native := phoneChat(t, host)
	owner := mac.Owner(proto.CapSessionMove)
	try, last := 0, ""
	defer func() {
		if t.Failed() {
			t.Log("last answer:", last)
		}
	}()
	// The move is refused until this Mac has heard of the session from the host.
	mac.eventually("the move starts", func() bool {
		try++
		id := fmt.Sprintf("home-%d", try)
		owner.Send(map[string]any{"type": "session.move", "id": id, "requestId": "home", "agentId": "devbox/" + native, "machineId": "", "now": false})
		got := owner.WaitFor("the move's answer", func(m Message) bool { return m.ID == id && (m.Type == "ack" || m.Type == "error") })
		last = got.Raw
		return got.Type == "ack"
	})
	moved := savedMove(owner, "home", "moved")
	if _, err := os.Stat(moved.NewPath); strings.Contains(moved.NewAgentID, "/") || err != nil {
		t.Fatalf("moved to %+v: %v", moved, err)
	}
}

func TestAThreadMovesIntoTheHostsScratchFoldersAndNotIntoAProject(t *testing.T) {
	mac, host := movePair(t)
	thread := mac.UserHome() + "/.zoes/sessions/calm-river"
	if err := os.MkdirAll(thread, 0o755); err != nil {
		t.Fatal(err)
	}
	thread, err := filepath.EvalSymlinks(thread)
	if err != nil {
		t.Fatal(err)
	}
	moveGit(t, thread, "init", "-q", "-b", "main")
	moveGit(t, thread, "-c", "user.name=e2e", "-c", "user.email=e2e@x", "commit", "-q", "--allow-empty", "-m", "init")
	if err := os.WriteFile(thread+"/notes.md", []byte("carried"), 0600); err != nil {
		t.Fatal(err)
	}
	mac.Owner(proto.CapRegistryV2).Send(map[string]any{"type": "project.add", "id": "add", "path": thread})
	phone := mac.Owner(proto.CapLaunch, proto.CapOrchestrator)
	mac.eventually("the thread's folder is listed", func() bool {
		phone.Send(map[string]any{"type": "project.list", "id": "projects"})
		return strings.Contains(phone.WaitFor("projects", func(m Message) bool { return m.Type == "project.list" && m.ID == "projects" }).Raw, thread)
	})
	create(phone, "r1", map[string]any{"project": thread, "checkout": map[string]any{"worktree": thread}, "provider": "claude", "access": "ask", "plan": false, "chat": true})
	done := reply(phone, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	mac.WaitScreen(done.TerminalID, "fake claude ready")
	owner := mac.Owner(proto.CapSessionMove, proto.CapSessionMoveOptions)
	owner.Send(map[string]any{"type": "session.move", "id": "start-move", "requestId": "thread-move", "agentId": done.AgentID, "machineId": "devbox", "now": true, "into": host.UserHome() + "/code/Chạy report"})
	moved := savedMove(owner, "thread-move", "moved")
	home, _ := filepath.EvalSymlinks(host.UserHome())
	if dir, name := filepath.Split(moved.NewPath); name != "calm-river" || filepath.Base(dir) != "sessions" || !strings.HasPrefix(dir, home+"/.") {
		t.Fatalf("landed in %s", moved.NewPath)
	}
	if b, err := os.ReadFile(moved.NewPath + "/notes.md"); err != nil || string(b) != "carried" {
		t.Fatal(string(b), err)
	}
	if _, err := os.Stat(host.UserHome() + "/code/Chạy report"); !os.IsNotExist(err) {
		t.Fatal("cloned into the asked folder")
	}
	if a, ok := hostAgent(t, host, moved.NewAgentID); !ok || a.Cwd != moved.NewPath {
		t.Fatalf("destination session %+v", a)
	}
	host.Owner(proto.CapRegistryV2).WaitFor("the host lists the thread's folder", func(m Message) bool {
		return m.Type == "registry.list" && strings.Contains(m.Raw, `"path":"`+moved.NewPath+`"`)
	})
}

func miseWrapped(h *Harness) {
	home := h.Home
	for _, kv := range h.Env {
		if v, ok := strings.CutPrefix(kv, "HOME="); ok {
			home = v
		}
	}
	bin := filepath.Join(home, "mise-bin")
	wrapper := fmt.Sprintf("#!/bin/sh\nif [ -f mise.toml ]; then\n  echo \"mise ERROR Config files in mise.toml are not trusted.\" >&2\n  exit 1\nfi\nexec '%s' \"$@\"\n", filepath.Join(binDir, "fake", "claude"))
	if err := os.MkdirAll(bin, 0o755); err != nil {
		h.t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(bin, "claude"), []byte(wrapper), 0o755); err != nil {
		h.t.Fatal(err)
	}
	for _, name := range []string{".zshenv", ".bash_profile", ".profile"} {
		f, err := os.OpenFile(filepath.Join(home, name), os.O_APPEND|os.O_WRONLY, 0)
		if err != nil {
			h.t.Fatal(err)
		}
		fmt.Fprintf(f, "export PATH='%s':$PATH\n", bin)
		f.Close()
	}
}

func TestAMoveWhoseAgentCantStartOnTheHostShowsWhatTheAgentPrinted(t *testing.T) {
	mac, host := linkedHost(t, miseWrapped)
	for _, h := range []*Harness{mac, host} {
		moveGit(t, h.Repo, "remote", "add", "origin", "https://example.invalid/app.git")
	}
	moveGit(t, mac.Repo, "checkout", "-qb", "moving")
	if err := os.WriteFile(mac.Repo+"/mise.toml", []byte("[env]\nAPP = \"1\"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	moveGit(t, mac.Repo, "add", "mise.toml")
	moveGit(t, mac.Repo, "-c", "user.name=e2e", "-c", "user.email=e2e@x", "-c", "commit.gpgsign=false", "commit", "-qm", "mise")
	phone, session := phoneChat(t, mac)
	phone.Prompt(session, "hello")
	phone.WaitFor("reply", streamOf(session, "assistant", "echo: hello"))
	owner := mac.Owner(proto.CapSessionMove)
	owner.Send(map[string]any{"type": "session.move", "id": "start", "requestId": "mise-move", "agentId": session, "machineId": "devbox", "now": false})
	msg := owner.WaitFor("failed move", func(m Message) bool {
		var f proto.SessionMoveUpdate
		_ = json.Unmarshal([]byte(m.Raw), &f)
		return m.Type == "session.move.update" && f.Move.State == "failed"
	})
	var f proto.SessionMoveUpdate
	_ = json.Unmarshal([]byte(msg.Raw), &f)
	if f.Move.Reason != "The agent exited 1" || !strings.Contains(f.Move.Detail, "mise ERROR Config files in mise.toml are not trusted.") {
		t.Fatalf("%+v", f.Move)
	}
}
