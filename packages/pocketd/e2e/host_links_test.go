//go:build unix

package e2e

import (
	"context"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"os/exec"
	"os/user"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/hosts"
	"pocketd/internal/proto"
)

func realLinkSSH(h *Harness) {
	path := filepath.Join(h.UserHome(), "link-bin")
	if err := os.MkdirAll(path, 0700); err != nil {
		h.t.Fatal(err)
	}
	entries, err := os.ReadDir(filepath.Join(binDir, "fake"))
	if err != nil {
		h.t.Fatal(err)
	}
	for _, e := range entries {
		if e.Name() != "ssh" {
			if err := os.Symlink(filepath.Join(binDir, "fake", e.Name()), filepath.Join(path, e.Name())); err != nil {
				h.t.Fatal(err)
			}
		}
	}
	value := path + ":/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin"
	h.Env = append(h.Env, "PATH="+value)
	for _, name := range []string{".zshenv", ".bash_profile", ".profile"} {
		f, err := os.OpenFile(filepath.Join(h.UserHome(), name), os.O_APPEND|os.O_WRONLY, 0)
		if err != nil {
			h.t.Fatal(err)
		}
		_, err = fmt.Fprintf(f, "export PATH='%s'\n", value)
		f.Close()
		if err != nil {
			h.t.Fatal(err)
		}
	}
}

func linkSSHD(t *testing.T, target *Harness) *proto.DirectDestination {
	t.Helper()
	sshd, err := exec.LookPath("sshd")
	if err != nil {
		t.Skip("direct host-link e2e requires a real sshd; sshd is not available")
	}
	dir := t.TempDir()
	key := filepath.Join(dir, "host_key")
	if out, err := exec.Command("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key).CombinedOutput(); err != nil {
		t.Fatalf("temporary host key: %v: %s", err, out)
	}
	public, err := os.ReadFile(key + ".pub")
	if err != nil {
		t.Fatal(err)
	}
	u, err := user.Current()
	if err != nil {
		t.Fatal(err)
	}
	d := &proto.DirectDestination{Address: "127.0.0.1", Port: freePort(t), User: u.Username, HostKey: strings.TrimSpace(string(public))}
	config := fmt.Sprintf("ListenAddress 127.0.0.1\nPort %d\nHostKey %s\nAuthorizedKeysFile %s\nPidFile %s\nStrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin yes\nLogLevel VERBOSE\nSubsystem sftp internal-sftp\n", d.Port, strconv.Quote(key), strconv.Quote(filepath.Join(target.UserHome(), ".ssh", "authorized_keys")), strconv.Quote(filepath.Join(dir, "pid")))
	path := filepath.Join(dir, "sshd_config")
	if err := os.WriteFile(path, []byte(config), 0600); err != nil {
		t.Fatal(err)
	}
	logPath := filepath.Join(dir, "sshd.log")
	log, err := os.Create(logPath)
	if err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command(sshd, "-D", "-e", "-f", path)
	cmd.Stdout, cmd.Stderr = log, log
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
		_ = cmd.Wait()
		log.Close()
		if t.Failed() {
			b, _ := os.ReadFile(logPath)
			t.Logf("sshd:\n%s", b)
		}
	})
	for until := time.Now().Add(5 * time.Second); time.Now().Before(until); {
		conn, err := net.DialTimeout("tcp", fmt.Sprintf("127.0.0.1:%d", d.Port), 100*time.Millisecond)
		if err == nil {
			conn.Close()
			return d
		}
		time.Sleep(20 * time.Millisecond)
	}
	t.Fatal("temporary sshd did not listen")
	return nil
}

func configureDirectLink(t *testing.T, h *Harness, config proto.DirectLinkConfig) proto.DirectLinkConfigured {
	t.Helper()
	client, err := hosts.Dial(t.Context(), h.Sock, "", func(string, []byte) {}, proto.CapHostLinks)
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	raw, err := client.Call(t.Context(), "host.links.configured", map[string]any{"type": "host.links.configure", "config": config})
	if err != nil {
		t.Fatal(err)
	}
	var reply proto.DirectLinkConfigured
	if err := json.Unmarshal(raw, &reply); err != nil {
		t.Fatal(err)
	}
	return reply
}

func TestAnAgentUsesADirectHostLinkWithTheMacStoppedAndRevocationTakesEffectAtOnce(t *testing.T) {
	if _, err := exec.LookPath("sshd"); err != nil {
		t.Skip("direct host-link e2e requires a real sshd; sshd is not available")
	}
	source := Start(t, launchReady(""), realLinkSSH, asHost)
	target := Start(t, launchReady(""), asHost)
	mac := Start(t)
	destination := linkSSHD(t, target)
	c := proto.DirectLinkConfig{ID: "link-one", SourceID: "vps1", TargetID: "vps2", SourceName: "vps1", TargetName: "host-supplied name", Action: "key"}
	public := configureDirectLink(t, source, c).PublicKey
	c.Action, c.PublicKey = "accept", public
	c.Policy = &proto.MachinePolicy{AgentsFromOthers: "run", HighestAccess: "edits"}
	configureDirectLink(t, target, c)
	c.Action, c.PublicKey, c.Policy, c.Destination = "connect", "", nil, destination
	c.TargetName = "Build box"
	configureDirectLink(t, source, c)
	mac.Stop(syscall.SIGTERM)
	if err := os.WriteFile(filepath.Join(source.Repo, "caller.txt"), []byte("uncommitted on vps1"), 0600); err != nil {
		t.Fatal(err)
	}
	phone, parent := chatOn(t, source, source.Paired(proto.CapLaunch, proto.CapOrchestrator), map[string]any{"chat": true, "access": "full"})
	phone.Prompt(parent, `mcp delegate_task {"task":"put-file result.txt built-on-vps2","title":"Direct work","target":{"environmentId":"vps2"}}`)
	var task proto.Delegation
	source.eventually("a task completed on vps2 with the Mac stopped", func() bool {
		tasks := delegationsOf(phone, parent)
		if len(tasks) == 0 {
			return false
		}
		task = tasks[0]
		return task.Status == "completed" || task.Status == "failed" || task.Status == "cancelled"
	})
	if task.Status != "completed" || task.EnvironmentID != "vps2" || task.MachineName != "Build box" || task.ResultBranch == "" {
		t.Fatalf("direct task: %+v; timeline: %q", task, timelineOf(phone, parent))
	}
	if text := gitOut(t, source.Repo, "show", task.ResultBranch+":caller.txt"); text != "uncommitted on vps1" {
		t.Fatal(text)
	}
	if text := gitOut(t, source.Repo, "show", task.ResultBranch+":result.txt"); text != "built-on-vps2" {
		t.Fatal(text)
	}
	if gitOut(t, source.Repo, "branch", "--show-current") != "main" {
		t.Fatal("result was merged")
	}
	if strings.Contains(gitOut(t, target.Repo, "worktree", "list"), "worktrees/tasks/") {
		t.Fatal("received result left a remote worktree")
	}
	ssh, err := exec.LookPath("ssh")
	if err != nil {
		t.Fatal(err)
	}
	keyDir := filepath.Join(source.Home, "state", "host-links", "link-one")
	args := []string{"-F", "/dev/null", "-T", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none", "-o", "StrictHostKeyChecking=yes", "-o", "GlobalKnownHostsFile=/dev/null", "-o", "HostKeyAlias=link-one", "-o", "UserKnownHostsFile=" + filepath.Join(keyDir, "known_hosts"), "-i", filepath.Join(keyDir, "key"), "-p", strconv.Itoa(destination.Port), "-l", destination.User}
	secret := filepath.Join(target.UserHome(), "private-fixture")
	if err := os.WriteFile(secret, []byte("private fixture contents"), 0600); err != nil {
		t.Fatal(err)
	}
	for _, command := range []string{"printf shell-escaped", "cat " + secret} {
		ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
		out, err := exec.CommandContext(ctx, ssh, append(args, "--", destination.Address, command)...).CombinedOutput()
		cancel()
		if err == nil || !strings.Contains(string(out), "Only framed task requests are allowed") || strings.Contains(string(out), "private fixture contents") || strings.Contains(string(out), "shell-escaped") {
			t.Fatalf("restricted key executed %q: %v: %s", command, err, out)
		}
	}
	ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
	out, err := exec.CommandContext(ctx, ssh, append(args, "-N", "-o", "ExitOnForwardFailure=yes", "-R", "0:127.0.0.1:1", "--", destination.Address)...).CombinedOutput()
	cancel()
	if err == nil || !strings.Contains(string(out), "remote port forwarding failed") {
		t.Fatalf("restricted task key forwarded a port: %v: %s", err, out)
	}
	owner := target.Owner(proto.CapMachinePolicy)
	var agents proto.AgentList
	json.Unmarshal([]byte(owner.WaitFor("the destination's own task access", func(m Message) bool { return m.Type == "agent.list" }).Raw), &agents)
	if len(agents.Agents) != 1 || agents.Agents[0].Access != "edits" {
		t.Fatalf("destination access: %+v", agents.Agents)
	}
	for _, value := range []string{"nothing", "run"} {
		owner.Send(map[string]any{"type": "machine.policy.set", "id": "policy-" + value, "policy": proto.MachinePolicy{MachineID: "vps1", AgentsFromOthers: value, HighestAccess: "edits"}})
		owner.WaitFor("destination policy saved", func(m Message) bool { return m.Type == "ack" && m.ID == "policy-"+value })
		if value == "nothing" {
			phone.Prompt(parent, `mcp delegate_task {"task":"must be denied by vps2","target":{"environmentId":"vps2"}}`)
			source.eventually("the destination's Nothing policy refuses the still-valid key", func() bool {
				tasks := delegationsOf(phone, parent)
				return len(tasks) == 2 && tasks[1].Status == "failed"
			})
		}
	}
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"vps2"}}`)
	child := owner.WaitFor("a linked task working on vps2", func(m Message) bool { return m.Type == "agent.update" && m.Agent.Status == "working" }).Agent
	var running proto.Delegation
	source.eventually("the originating linked task", func() bool {
		tasks := delegationsOf(phone, parent)
		if len(tasks) != 3 {
			return false
		}
		running = tasks[2]
		return running.TaskID != ""
	})
	phone.Prompt(parent, `mcp task_cancel {"taskId":"`+running.TaskID+`"}`)
	target.WaitScreen(child.TerminalID, "interrupt")
	source.eventually("the originating linked task cancelled", func() bool { return delegationsOf(phone, parent)[2].Status == "cancelled" })
	c.Action, c.Destination = "revoke", nil
	configureDirectLink(t, target, c)
	phone.Prompt(parent, `mcp delegate_task {"task":"must fail","target":{"environmentId":"vps2"}}`)
	source.eventually("the same key is refused immediately after destination revocation", func() bool {
		tasks := delegationsOf(phone, parent)
		return len(tasks) == 4 && tasks[3].Status == "failed"
	})
	if _, err := os.Stat(filepath.Join(source.Home, "state", "host-links", "link-one", "key")); err != nil {
		t.Fatal("source key unexpectedly left the source", err)
	}
	if _, err := os.Stat(filepath.Join(target.Home, "state", "host-links", "link-one", "key")); !os.IsNotExist(err) {
		t.Fatal("destination received a private key", err)
	}
}
