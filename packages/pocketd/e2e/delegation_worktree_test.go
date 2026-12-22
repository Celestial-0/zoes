//go:build unix

package e2e

import (
	"encoding/json"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/ops"
	"pocketd/internal/proto"
	"pocketd/internal/worktree"
)

func TestAWorktreeChildStartsFromTheParentsHeadAndTheResultSaysTheParentIsDirty(t *testing.T) {
	h, phone, _, parent := chatClaude(t)
	git := func(args ...string) string {
		return gitOut(t, h.Repo, append([]string{"-c", "user.name=e2e", "-c", "user.email=e2e@x", "-c", "commit.gpgsign=false"}, args...)...)
	}
	git("switch", "-q", "-c", "feature")
	file := filepath.Join(h.Repo, "notes.txt")
	os.WriteFile(file, []byte("committed\n"), 0o644)
	git("add", "notes.txt")
	git("commit", "-q", "-m", "notes")
	os.WriteFile(file, []byte("edited, not committed\n"), 0o644)
	head := git("rev-parse", "HEAD")

	phone.Prompt(parent, `mcp delegate_task {"task":"read the notes","title":"Notes"}`)

	phone.WaitFor("the warning", saysAbout(parent, "uncommitted changes", "starts from your HEAD commit"))
	child := childOf(phone, parent).Agent
	if child.Branch == "main" || child.Branch == "feature" {
		t.Fatalf("the child's branch is %q, want one of its own", child.Branch)
	}
	var worktree string
	for _, line := range strings.Split(git("worktree", "list", "--porcelain"), "\n") {
		if path, ok := strings.CutPrefix(line, "worktree "); ok && path != h.Repo {
			worktree = path
		}
	}
	if worktree == "" {
		t.Fatal("no worktree for the child")
	}
	if got := gitOut(t, worktree, "rev-parse", "HEAD"); got != head {
		t.Errorf("the child's worktree is at %s, want the parent's HEAD %s", got, head)
	}
	if got, _ := os.ReadFile(filepath.Join(worktree, "notes.txt")); string(got) != "committed\n" {
		t.Errorf("the child's notes.txt = %q, want the committed one", got)
	}
}

func TestTwoWorktreeChildrenWithTheSameTitleGetBranchesOfTheirOwn(t *testing.T) {
	h, phone, _, parent := chatClaude(t)
	for range 2 {
		phone.Prompt(parent, `mcp delegate_task {"task":"read the notes","title":"Notes"}`)
		phone.WaitStatus(parent, "done")
	}
	var ts []proto.Delegation
	h.eventually("two tasks started or failed", func() bool {
		ts = delegationsOf(phone, parent)
		return len(ts) == 2 && ts[0].Status != "queued" && ts[0].Status != "starting" && ts[1].Status != "queued" && ts[1].Status != "starting"
	})
	for _, d := range ts {
		if d.Status == "failed" {
			t.Fatalf("a task failed: %+v", d)
		}
	}
	branches := map[string]bool{}
	for _, line := range strings.Split(gitOut(t, h.Repo, "worktree", "list", "--porcelain"), "\n") {
		if b, ok := strings.CutPrefix(line, "branch "); ok {
			branches[b] = true
		}
	}
	if len(branches) != 3 {
		t.Fatalf("branches %v, want the repo's and one for each child", branches)
	}
}

func delegatedInWorktrees(t *testing.T, h *Harness) (parentTree, childTree string) {
	t.Helper()
	phone := h.Owner()
	create(phone, "r1", inRepo(h, map[string]any{"chat": true, "checkout": map[string]any{"new": map[string]any{"name": "calm-otter"}}}))
	done := reply(phone, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	h.WaitScreen(done.TerminalID, "fake claude ready")
	phone.Prompt(done.AgentID, `mcp delegate_task {"task":"hello","title":"Notes"}`)
	// The child can finish before the fake's prompt-based branch rename lands.
	phone.WaitFor("the child done and its branch renamed", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.Parent == done.AgentID && m.Agent.Status == "done" && m.Agent.Branch == "say-hello"
	})
	for _, line := range strings.Split(gitOut(t, h.Repo, "worktree", "list", "--porcelain"), "\n") {
		path, ok := strings.CutPrefix(line, "worktree ")
		switch {
		case !ok || path == h.Repo:
		case strings.HasSuffix(path, "calm-otter"):
			parentTree = path
		default:
			childTree = path
		}
	}
	if parentTree == "" || childTree == "" {
		t.Fatalf("worktrees %q and %q, want the parent's and the child's", parentTree, childTree)
	}
	return parentTree, childTree
}

func TestDeletingTheParentsWorktreeFromThePhoneTakesTheOneItsSubagentWorkedIn(t *testing.T) {
	h := Start(t, launchReady(""))
	parentTree, childTree := delegatedInWorktrees(t, h)

	workspace := h.Owner(proto.CapWorkspace)
	workspace.Send(map[string]any{"type": "worktree.delete", "id": "wd", "path": parentTree, "deleteBranch": true, "force": true})
	if m := workspace.WaitFor("the delete's answer", func(m Message) bool { return m.ID == "wd" }); m.Type != "ack" {
		t.Fatalf("got %s", m.Raw)
	}
	for _, tree := range []string{parentTree, childTree} {
		if _, err := os.Stat(tree); !os.IsNotExist(err) {
			t.Errorf("%s stayed: %v", tree, err)
		}
	}
	if branches := gitOut(t, h.Repo, "branch", "--format=%(refname:short)"); branches != "main" {
		t.Errorf("branches %q, want main alone", branches)
	}
}

func TestDeletingTheParentsWorktreeTakesTheSubagentsThoughTheClosedChildCleansItUpToo(t *testing.T) {
	h := Start(t, launchReady(""))
	parentTree, childTree := delegatedInWorktrees(t, h)
	// Slow enough that the closed child's own cleanup reaches its worktree before the delete does.
	os.MkdirAll(filepath.Join(h.Repo, worktree.ConfigDir), 0o755)
	os.WriteFile(worktree.ConfigPath(h.Repo, worktree.ConfigFile), []byte(`{"teardown":["sleep 1"]}`), 0o644)

	workspace := h.Owner(proto.CapWorkspace)
	workspace.Send(map[string]any{"type": "worktree.delete", "id": "wd", "path": parentTree, "deleteBranch": true, "force": true})
	if m := workspace.WaitFor("the delete's answer", func(m Message) bool { return m.ID == "wd" }); m.Type != "ack" {
		t.Fatalf("got %s", m.Raw)
	}
	for _, tree := range []string{parentTree, childTree} {
		if _, err := os.Stat(tree); !os.IsNotExist(err) {
			t.Errorf("%s stayed: %v", tree, err)
		}
	}
}

// As the dev server of TestDeletingAWorktreeStopsTheServerItsTerminalLeft, this test binary detaches, listens, and
// writes its cache again whenever it's gone.
func init() {
	if os.Getenv("E2E_DEV_SERVER") == "" {
		return
	}
	syscall.Setsid()
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		os.Exit(1)
	}
	dir, _ := os.Getwd()
	cache := filepath.Join(dir, "node_modules", ".vite")
	for i, end := 0, time.Now().Add(time.Minute); time.Now().Before(end); i++ {
		os.MkdirAll(cache, 0o755)
		os.WriteFile(filepath.Join(cache, strconv.Itoa(i%500)), nil, 0o644)
		if i == 500 {
			os.WriteFile(filepath.Join(cache, "pid"), []byte(strconv.Itoa(os.Getpid())), 0o644)
		}
	}
	l.Close()
	os.Exit(0)
}

func TestDeletingAWorktreeStopsTheServerItsTerminalLeft(t *testing.T) {
	h := Start(t, launchReady(""))
	desktop := h.Owner(proto.CapWorkspace)
	desktop.Send(map[string]any{"type": "worktree.create", "id": "w", "requestId": "r1", "project": h.Repo, "name": "calm-otter"})
	made := desktop.WaitFor("the worktree", func(m Message) bool { return m.Type == "worktree.created" || m.Type == "error" })
	if made.Type != "worktree.created" {
		t.Fatalf("got %s", made.Raw)
	}
	var tree proto.WorktreeCreated
	json.Unmarshal([]byte(made.Raw), &tree)
	c := h.Ops()
	c.Send(ops.Msg{Op: "spawn", Cmd: "sh", Args: []string{"-c", `E2E_DEV_SERVER=1 "$0" &`, os.Args[0]}, Cwd: tree.Path, Env: h.Env, Cols: 100, Rows: 30})
	if m, err := c.Recv(); err != nil || m.Ev != "spawned" {
		t.Fatalf("spawn: %+v %v", m, err)
	}
	var pid int
	h.eventually("the server writing", func() bool {
		raw, _ := os.ReadFile(filepath.Join(tree.Path, "node_modules", ".vite", "pid"))
		pid, _ = strconv.Atoi(string(raw))
		return pid > 0
	})
	t.Cleanup(func() { syscall.Kill(pid, syscall.SIGKILL) })

	desktop.Send(map[string]any{"type": "worktree.delete", "id": "wd", "path": tree.Path, "deleteBranch": true, "force": true})
	if m := desktop.WaitFor("the delete's answer", func(m Message) bool { return m.ID == "wd" }); m.Type != "ack" {
		t.Errorf("got %s", m.Raw)
	}
	if err := syscall.Kill(pid, 0); err == nil {
		t.Error("the server still runs")
	}
	time.Sleep(time.Second)
	if _, err := os.Stat(tree.Path); !os.IsNotExist(err) {
		t.Errorf("%s is there: %v", tree.Path, err)
	}
	if branches := gitOut(t, h.Repo, "branch", "--format=%(refname:short)"); branches != "main" {
		t.Errorf("branches %q, want main alone", branches)
	}
}

func TestDeletingAWorktreeADetachedServerNeverStopsWritingInTakesItsBranch(t *testing.T) {
	h := Start(t, launchReady(""))
	desktop := h.Owner(proto.CapWorkspace)
	desktop.Send(map[string]any{"type": "worktree.create", "id": "w", "requestId": "r1", "project": h.Repo, "name": "calm-otter"})
	made := desktop.WaitFor("the worktree", func(m Message) bool { return m.Type == "worktree.created" || m.Type == "error" })
	if made.Type != "worktree.created" {
		t.Fatalf("got %s", made.Raw)
	}
	var tree proto.WorktreeCreated
	json.Unmarshal([]byte(made.Raw), &tree)
	server := exec.Command("sh", "-c", `mkdir -p node_modules/.vite && cd node_modules/.vite && i=0 && while :; do echo x >"$PWD/$((i % 500))"; i=$((i + 1)); done`)
	server.Dir = tree.Path
	server.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	if err := server.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { server.Process.Kill(); server.Wait() })
	h.eventually("the server writing", func() bool {
		_, err := os.Stat(filepath.Join(tree.Path, "node_modules", ".vite", "499"))
		return err == nil
	})

	desktop.Send(map[string]any{"type": "worktree.delete", "id": "wd", "path": tree.Path, "deleteBranch": true, "force": true})
	m := desktop.WaitFor("the delete's answer", func(m Message) bool { return m.ID == "wd" })
	if _, err := os.Stat(tree.Path); m.Type == "ack" && !os.IsNotExist(err) {
		t.Errorf("acked, but the folder stayed: %v", err)
	}
	if m.Type != "ack" && !strings.Contains(m.Raw, "its folder couldn't be deleted") {
		t.Errorf("got %s", m.Raw)
	}
	if list := gitOut(t, h.Repo, "worktree", "list"); strings.Contains(list, "calm-otter") {
		t.Errorf("git still lists it:\n%s", list)
	}
	if branches := gitOut(t, h.Repo, "branch", "--format=%(refname:short)"); branches != "main" {
		t.Errorf("branches %q, want main alone", branches)
	}
}

func TestAWorktreeHandedOffUnderAnotherMacsProjectNameIsDeletedFromTheDesktop(t *testing.T) {
	h := Start(t, launchReady(""))
	tree := filepath.Join(h.Home, ".anywhere", "worktrees", "coding-pocket", "feat")
	gitOut(t, h.Repo, "worktree", "add", "-q", "-b", "feat", tree)
	if err := os.WriteFile(filepath.Join(gitOut(t, tree, "rev-parse", "--absolute-git-dir"), "anywhere"), nil, 0o644); err != nil {
		t.Fatal(err)
	}

	desktop := h.Owner(proto.CapWorkspace, proto.CapWorktrees)
	for _, m := range []map[string]any{
		{"type": "worktree.inspect", "id": "wi", "path": tree},
		{"type": "worktree.delete", "id": "wd", "path": tree},
	} {
		desktop.Send(m)
		if got := desktop.WaitFor("the answer", func(r Message) bool { return r.ID == m["id"] }); got.Type == "error" {
			t.Fatalf("%s: %s", m["type"], got.Raw)
		}
	}
	if _, err := os.Stat(tree); !os.IsNotExist(err) {
		t.Fatalf("%s stayed: %v", tree, err)
	}
}

func TestAWorktreesSubagentWorktreesAreListedForADesktopOnceItsSessionsClosed(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner()
	create(phone, "r1", inRepo(h, map[string]any{"chat": true, "checkout": map[string]any{"new": map[string]any{"name": "calm-otter"}}}))
	done := reply(phone, "agent.created", "error")
	if done.Type != "agent.created" {
		t.Fatalf("got %s", done.Raw)
	}
	h.WaitScreen(done.TerminalID, "fake claude ready")
	phone.Prompt(done.AgentID, `mcp delegate_task {"task":"hello","title":"Notes"}`)
	phone.WaitFor("the child done", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.Parent == done.AgentID && m.Agent.Status == "done"
	})
	var parentTree, childTree string
	for _, line := range strings.Split(gitOut(t, h.Repo, "worktree", "list", "--porcelain"), "\n") {
		path, ok := strings.CutPrefix(line, "worktree ")
		switch {
		case !ok || path == h.Repo:
		case strings.HasSuffix(path, "calm-otter"):
			parentTree = path
		default:
			childTree = path
		}
	}
	child := childOf(phone, done.AgentID).Agent
	// Uncommitted work keeps the child's worktree once its session closes.
	os.WriteFile(filepath.Join(childTree, "notes.md"), []byte("half done"), 0o644)
	h.Ops().Send(ops.Msg{Op: "close", ID: done.TerminalID})
	h.eventually("the parent's and child's terminals to end", func() bool { return !h.lists(done.TerminalID) && !h.lists(child.TerminalID) })

	c := h.Ops()
	c.Send(ops.Msg{Op: "worktree.subagents", ID: "s", Path: parentTree})
	if r, err := c.Recv(); err != nil || r.Ev != "worktree.subagents" || len(r.Trees) != 1 || r.Trees[0].Path != childTree || r.Trees[0].Since != worktree.MadeAt(childTree) || r.Trees[0].Since == 0 || r.Trees[0].Host != "" {
		t.Fatalf("got %+v %v, want [%s]", r, err, childTree)
	}
	c.Send(ops.Msg{Op: "worktree.subagents", ID: "c", Path: childTree})
	if r, err := c.Recv(); err != nil || r.Ev != "worktree.subagents" || len(r.Trees) != 0 {
		t.Fatalf("got %+v %v, want none below the child's", r, err)
	}
}

// listedTrees is the worktrees pocketd lists for the harness's project.
func listedTrees(t *testing.T, p *Phone, id string) []string {
	t.Helper()
	p.Send(map[string]any{"type": "project.list", "id": id})
	var list proto.ProjectList
	json.Unmarshal([]byte(p.WaitFor("project.list", func(m Message) bool { return m.Type == "project.list" && m.ID == id }).Raw), &list)
	var out []string
	for _, w := range list.Projects[0].Worktrees {
		out = append(out, w.Path)
	}
	return out
}

func childTree(t *testing.T, h *Harness) string {
	t.Helper()
	for _, line := range strings.Split(gitOut(t, h.Repo, "worktree", "list", "--porcelain"), "\n") {
		if path, ok := strings.CutPrefix(line, "worktree "); ok && path != h.Repo {
			return path
		}
	}
	t.Fatal("no worktree for the child")
	return ""
}

func TestAChildsWorktreeStaysOffTheListAndGoesWithItsBranchOnceItsSessionCloses(t *testing.T) {
	h, phone, term, parent := chatClaude(t)
	workspace := h.Owner(proto.CapWorkspace)
	phone.Prompt(parent, `mcp delegate_task {"task":"hello","title":"Notes"}`)
	child := phone.WaitFor("the child done", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.Parent == parent && m.Agent.Status == "done"
	}).Agent
	tree := childTree(t, h)
	if got := listedTrees(t, workspace, "l1"); slices.Contains(got, tree) {
		t.Fatalf("the child's worktree is listed: %v", got)
	}

	h.Ops().Send(ops.Msg{Op: "close", ID: term})
	phone.WaitAll("both closed", statusOf(parent, "closed"), statusOf(child.ID, "closed"))
	h.eventually("the child's worktree to go", func() bool {
		_, err := os.Stat(tree)
		return os.IsNotExist(err)
	})
	h.eventually("its branch to go", func() bool { return gitOut(t, h.Repo, "branch", "--format=%(refname:short)") == "main" })
}

func TestAChildsWorktreeHoldingUncommittedWorkStaysAndComesOnTheListOnceItsSessionCloses(t *testing.T) {
	h, phone, term, parent := chatClaude(t)
	workspace := h.Owner(proto.CapWorkspace)
	phone.Prompt(parent, `mcp delegate_task {"task":"hello","title":"Notes"}`)
	child := phone.WaitFor("the child done", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.Parent == parent && m.Agent.Status == "done"
	}).Agent
	tree := childTree(t, h)
	os.WriteFile(filepath.Join(tree, "notes.md"), []byte("half done"), 0o644)

	h.Ops().Send(ops.Msg{Op: "close", ID: term})
	phone.WaitAll("both closed", statusOf(parent, "closed"), statusOf(child.ID, "closed"))
	asked := 0
	h.eventually("the child's worktree on the list", func() bool {
		asked++
		return slices.Contains(listedTrees(t, workspace, "l"+strconv.Itoa(asked)), tree)
	})
	if _, err := os.Stat(filepath.Join(tree, "notes.md")); err != nil {
		t.Fatalf("the unfinished work went: %v", err)
	}
}
