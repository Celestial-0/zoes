//go:build unix

package e2e

import (
	"crypto/rand"
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/sharework"
	"pocketd/internal/statedb"
)

func TestALocalDelegatedChildUsesOnlyItsReservedSlot(t *testing.T) {
	for _, isolation := range []string{"worktree", "shared"} {
		t.Run(isolation, func(t *testing.T) {
			h, phone, _, parent := chatClaude(t)
			phone.Prompt(parent, `mcp delegate_task {"task":"hang","isolation":"`+isolation+`"}`)
			message := phone.WaitFor("the local child working", func(m Message) bool {
				return m.Type == "agent.update" && m.Agent.Parent == parent && m.Agent.Status == "working"
			})
			var update proto.AgentUpdate
			if err := json.Unmarshal([]byte(message.Raw), &update); err != nil {
				t.Fatal(err)
			}
			h.eventually("the local task launched", func() bool {
				tasks := delegationsOf(phone, parent)
				return len(tasks) == 1 && tasks[0].Status == "working"
			})
			db, err := statedb.OpenReadOnly(h.Home)
			if err != nil {
				t.Fatal(err)
			}
			defer db.Close()
			unreserved, err := sharework.New(db).Unreserved("", []proto.AgentSummary{update.Agent})
			if err != nil || unreserved != 0 {
				t.Fatalf("local child counted beyond its reservation: %d, %v", unreserved, err)
			}
		})
	}
}

func TestCancellingARelayedTaskInterruptsItsDestinationChild(t *testing.T) {
	for _, action := range []string{"cancel", "close parent", "cancel queued"} {
		t.Run(action, func(t *testing.T) {
			mac, host := linkedHost(t)
			owner := mac.Owner(proto.CapShareWork, proto.CapMachinePolicy)
			owner.Send(map[string]any{"type": "machine.policy.set", "id": "allow-mac", "policy": proto.MachinePolicy{MachineID: "", AgentsFromOthers: "run", HighestAccess: "edits"}})
			owner.WaitFor("Mac policy saved", func(m Message) bool { return m.Type == "ack" && m.ID == "allow-mac" })
			owner.Send(map[string]any{"type": "machine.tasks.set", "id": "host-bridge", "settings": proto.MachineTasks{MachineID: "devbox", Limit: 8, ThroughMac: true}})
			owner.WaitFor("host toggle saved", func(m Message) bool { return m.Type == "ack" && m.ID == "host-bridge" })
			if action == "cancel queued" {
				setTaskLimit(owner, "", 1)
				busy, id := phoneChat(t, mac)
				busy.Prompt(id, "hang")
				busy.WaitStatus(id, "working")
			}
			phone, parent := phoneChat(t, host)
			phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"this-mac"}}`)
			var terminal string
			if action != "cancel queued" {
				terminal = owner.WaitFor("the relayed child working", func(m Message) bool {
					return m.Type == "agent.update" && m.Agent.Parent == "devbox/"+parent && m.Agent.Status == "working"
				}).Agent.TerminalID
			}
			var task proto.Delegation
			host.eventually("the originating relay", func() bool {
				tasks := delegationsOf(phone, parent)
				if len(tasks) != 1 {
					return false
				}
				task = tasks[0]
				return true
			})
			db, err := statedb.OpenReadOnly(mac.Home)
			if err != nil {
				t.Fatal(err)
			}
			defer db.Close()
			placements := sharework.New(db)
			placement := "through-devbox-" + task.TaskID
			if action == "cancel queued" {
				mac.eventually("the queued relay", func() bool { return placements.Waiting(placement) })
			}
			if action != "close parent" {
				phone.Prompt(parent, `mcp task_cancel {"taskId":"`+task.TaskID+`"}`)
			} else {
				phone.Send(map[string]any{"type": "agent.close", "id": "close-parent", "agentId": parent})
			}
			t.Cleanup(func() {
				if t.Failed() {
					t.Logf("parent timeline: %q", timelineOf(phone, parent))
					for _, h := range []*Harness{host, mac} {
						b, _ := os.ReadFile(filepath.Join(h.Home, "logs", "pocketd.log"))
						t.Log(string(b))
					}
				}
			})
			host.eventually("the originating task cancelled", func() bool {
				return delegationsOf(phone, parent)[0].Status == "cancelled"
			})
			if terminal != "" {
				mac.WaitScreen(terminal, "interrupt")
			}
			mac.eventually("the destination reservation released", func() bool {
				var state string
				return db.QueryRow(`SELECT state FROM task_placements WHERE id=?`, placement).Scan(&state) == nil && state == "done"
			})
		})
	}
}

func TestAHostTaskReadsAnUncommittedEditAndReturnsItsChangeAsABranch(t *testing.T) {
	mac, host := linkedHost(t)
	t.Cleanup(func() {
		if t.Failed() {
			for _, h := range []*Harness{mac, host} {
				b, _ := os.ReadFile(filepath.Join(h.Home, "logs", "pocketd.log"))
				t.Log(string(b))
			}
		}
	})
	if err := os.WriteFile(filepath.Join(mac.Repo, "caller.txt"), []byte("not committed\n"), 0600); err != nil {
		t.Fatal(err)
	}
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"copy-file caller.txt result.txt","title":"Desktop tests","target":{"environmentId":"devbox"}}`)
	var task proto.Delegation
	mac.eventually("task result", func() bool {
		tasks := delegationsOf(phone, parent)
		if len(tasks) == 0 {
			return false
		}
		task = tasks[0]
		if task.Status == "failed" {
			t.Fatalf("%+v", task)
		}
		return task.Status == "completed"
	})
	if task.ResultBranch != "zoes/task-desktop-tests" || !strings.Contains(task.Summary, "not committed") {
		t.Fatalf("%+v", task)
	}
	out, err := exec.Command("git", "-C", mac.Repo, "show", task.ResultBranch+":result.txt").CombinedOutput()
	if err != nil || string(out) != "not committed\n" {
		t.Fatalf("%s %v", out, err)
	}
	if _, err = os.Stat(filepath.Join(mac.Repo, "result.txt")); !os.IsNotExist(err) {
		t.Fatal("result merged", err)
	}
}

func signedForTasks(h *Harness) {
	dir := filepath.Join(h.UserHome(), ".claude")
	if err := os.MkdirAll(dir, 0700); err != nil {
		h.t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, ".credentials.json"), []byte(`{"claudeAiOauth":{"accessToken":"test-task-token"}}`), 0600); err != nil {
		h.t.Fatal(err)
	}
}
func setTaskLimit(p *Phone, id string, limit int) {
	p.Send(map[string]any{"type": "machine.tasks.set", "id": "limit-" + id, "settings": map[string]any{"machineId": id, "limit": limit, "throughMac": false}})
	p.WaitFor("task limit saved", func(m Message) bool { return m.Type == "ack" && m.ID == "limit-"+id })
}
func TestTenAutoTasksSpreadAndRespectTheMachineLimits(t *testing.T) {
	mac, _ := linkedHost(t, signedForTasks)
	signedForTasks(mac)
	owner := mac.Owner(proto.CapShareWork)
	setTaskLimit(owner, "", 5)
	setTaskLimit(owner, "devbox", 5)
	if out, code := mac.Pocketd("config", "set", "orchestrator.perSession", "20"); code != 0 {
		t.Fatalf("%s", out)
	}
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp-ten delegate_task {"task":"hang","target":{"environmentId":"auto"}}`)
	mac.eventually("ten placed tasks", func() bool {
		tasks := delegationsOf(phone, parent)
		if len(tasks) != 10 {
			return false
		}
		counts := map[string]int{}
		for _, task := range tasks {
			if task.Status == "failed" {
				t.Fatalf("%+v", task)
			}
			if task.Status != "working" {
				return false
			}
			counts[task.EnvironmentID]++
		}
		if counts[""] > 5 || counts["devbox"] > 5 {
			t.Fatal(counts)
		}
		return counts[""] == 5 && counts["devbox"] == 5
	})
}

func hostRelay(t *testing.T, on, localAllowed bool) (*Harness, *Phone, string) {
	t.Helper()
	mac, host := linkedHost(t)
	owner := mac.Owner(proto.CapShareWork, proto.CapMachinePolicy)
	if localAllowed {
		owner.Send(map[string]any{"type": "machine.policy.set", "id": "allow-mac", "policy": proto.MachinePolicy{MachineID: "", AgentsFromOthers: "run", HighestAccess: "edits"}})
		owner.WaitFor("Mac policy saved", func(m Message) bool { return m.Type == "ack" && m.ID == "allow-mac" })
	}
	owner.Send(map[string]any{"type": "machine.tasks.set", "id": "host-bridge", "settings": proto.MachineTasks{MachineID: "devbox", Limit: 8, ThroughMac: on}})
	owner.WaitFor("host toggle saved", func(m Message) bool { return m.Type == "ack" && m.ID == "host-bridge" })
	phone, parent := phoneChat(t, host)
	return host, phone, parent
}
func relayTask(t *testing.T, p *Phone, parent string) proto.Delegation {
	t.Helper()
	p.Prompt(parent, `mcp delegate_task {"task":"copy-file caller.txt result.txt","title":"Through Mac","target":{"environmentId":"this-mac"}}`)
	var task proto.Delegation
	p.WaitFor("host relay terminal result", func(m Message) bool {
		if m.Type != "delegation.update" || m.AgentID != parent {
			return false
		}
		var update proto.DelegationUpdate
		if err := json.Unmarshal([]byte(m.Raw), &update); err != nil {
			t.Fatal(err)
		}
		task = update.Delegation
		return task.Status == "completed" || task.Status == "failed"
	})
	return task
}
func TestAHostCannotRequestTasksThroughTheMacWhileTheToggleIsOff(t *testing.T) {
	_, phone, parent := hostRelay(t, false, true)
	if task := relayTask(t, phone, parent); task.Status != "failed" {
		t.Fatal(task)
	}
}
func TestAHostCannotUseThisMacWhileItsPolicyIsNothing(t *testing.T) {
	_, phone, parent := hostRelay(t, true, false)
	if task := relayTask(t, phone, parent); task.Status != "failed" || !strings.Contains(task.Error, "available") {
		t.Fatal(task)
	}
}
func TestAnEnabledHostReturnsItsTaskBranchThroughTheMacsExistingConnection(t *testing.T) {
	host, phone, parent := hostRelay(t, true, true)
	if err := os.WriteFile(filepath.Join(host.Repo, "caller.txt"), []byte("from host\n"), 0600); err != nil {
		t.Fatal(err)
	}
	task := relayTask(t, phone, parent)
	if task.Status != "completed" || task.ResultBranch != "zoes/task-through-mac" {
		t.Fatal(task)
	}
	out, err := exec.Command("git", "-C", host.Repo, "show", task.ResultBranch+":result.txt").CombinedOutput()
	if err != nil || string(out) != "from host\n" {
		t.Fatalf("%s %v", out, err)
	}
}

func TestABundleOverFiftyMegabytesAsksBeforeSendingAnyCode(t *testing.T) {
	mac, host := linkedHost(t)
	data := make([]byte, 51*1024*1024)
	if _, err := rand.Read(data); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(mac.Repo, "large.bin"), data, 0600); err != nil {
		t.Fatal(err)
	}
	owner := mac.Owner(proto.CapMachinePolicy)
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"large task","target":{"environmentId":"devbox"}}`)
	// The card comes only after pocketd hashes, compresses and bundles the 51MB, which a busy CI runner takes past 10s to do.
	card := machineCardWithin(owner, time.Minute, "send")
	if card.Machine.Bytes <= 50*1024*1024 {
		t.Fatal(card.Machine.Bytes)
	}
	if entries, err := os.ReadDir(filepath.Join(host.UserHome(), ".zoes", "move")); err == nil && len(entries) > 0 {
		t.Fatal("code sent before approval")
	}
	answerMachine(owner, card, "deny")
	phone.WaitFor("large task denied", func(m Message) bool {
		return m.Type == "delegation.update" && m.AgentID == parent && m.Delegation.Status == "failed"
	})
}

func TestTheHostsOwnDaemonStoresTheLimitChosenOnTheMac(t *testing.T) {
	mac, host := linkedHost(t)
	owner := mac.Owner(proto.CapShareWork)
	setTaskLimit(owner, "devbox", 3)
	native := host.Owner(proto.CapShareWork)
	native.WaitFor("the host's own agent limit", func(m Message) bool {
		if m.Type != "machine.tasks.list" {
			return false
		}
		var list proto.MachineTasksList
		if err := json.Unmarshal([]byte(m.Raw), &list); err != nil {
			t.Fatal(err)
		}
		for _, row := range list.Items {
			if row.MachineID == "" && row.Limit == 3 {
				return true
			}
		}
		return false
	})
}

func TestAutoPlacementSkipsAnOfflineHostWithoutWaitingForIt(t *testing.T) {
	mac, host := linkedHost(t, signedForTasks)
	signedForTasks(mac)
	dropLink(t, mac, host)
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"auto"}}`)
	task := hostTask(mac, phone, parent, 1, "working")
	if task.EnvironmentID != "" {
		t.Fatal("placed on an offline machine", task)
	}
}

func TestARelayedTaskRejectsAMissingExplicitProjectInsteadOfUsingTheCallersProject(t *testing.T) {
	_, phone, parent := hostRelay(t, true, true)
	phone.Prompt(parent, `mcp delegate_task {"task":"check the project","target":{"environmentId":"this-mac","projectId":"missing-project"}}`)
	phone.WaitFor("the explicit project was checked on the destination", func(m Message) bool {
		if m.Type != "delegation.update" || m.AgentID != parent {
			return false
		}
		var update proto.DelegationUpdate
		if err := json.Unmarshal([]byte(m.Raw), &update); err != nil {
			t.Fatal(err)
		}
		task := update.Delegation
		if task.Status != "completed" && task.Status != "failed" {
			return false
		}
		if task.Status != "failed" || !strings.Contains(task.Error, `has no project "missing-project"`) {
			t.Fatalf("the relay ignored the explicit project: %+v", task)
		}
		return true
	})
}

// otherOS is the requirement no Machine in a test meets, as every pocketd here runs on this one's OS, and its name.
func otherOS() (string, string) {
	if runtime.GOOS == "darwin" {
		return "linux", "Linux"
	}
	return "macos", "macOS"
}

func thisOS() string {
	if runtime.GOOS == "darwin" {
		return "macos"
	}
	return "linux"
}

func TestAnAutoTaskNeedingAnOSLandsOnlyOnAMachineRunningIt(t *testing.T) {
	other, name := otherOS()
	mac, _ := linkedHost(t, signedForTasks)
	signedForTasks(mac)
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"auto"},"requires":{"os":"`+other+`"}}`)
	mac.eventually("the task for the other OS refused", func() bool {
		tasks := delegationsOf(phone, parent)
		if len(tasks) == 1 && tasks[0].Status != "queued" && tasks[0].Status != "starting" && tasks[0].Status != "failed" {
			t.Fatalf("%+v", tasks[0])
		}
		return len(tasks) == 1 && tasks[0].Status == "failed" && strings.Contains(tasks[0].Error, "No "+name+" machine can take this task")
	})
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"auto"},"requires":{"os":"`+thisOS()+`"}}`)
	mac.eventually("the task for this OS working", func() bool {
		tasks := delegationsOf(phone, parent)
		return len(tasks) == 2 && tasks[1].Status == "working"
	})
}

func TestCapabilitiesListEveryMachineAnAutoTaskCanGoToAndMarkTheCallers(t *testing.T) {
	mac, _ := linkedHost(t, signedForTasks)
	signedForTasks(mac)
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, "mcp orchestrator_capabilities {}")
	phone.WaitFor("both machines listed", func(m Message) bool {
		at := strings.Index(m.Item.Text, "{")
		if m.Type != "agent.stream" || m.AgentID != parent || m.Item.Kind != "assistant" || at < 0 {
			return false
		}
		var caps struct {
			Notes    []string                `json:"notes"`
			Machines []sharework.MachineInfo `json:"machines"`
		}
		if json.Unmarshal([]byte(m.Item.Text[at:]), &caps) != nil {
			return false
		}
		if !strings.Contains(strings.Join(caps.Notes, " "), "resultBranch") {
			t.Fatalf("no guidance: %q", caps.Notes)
		}
		ids := map[string]sharework.MachineInfo{}
		for _, info := range caps.Machines {
			ids[info.EnvironmentID] = info
		}
		local, devbox := ids[""], ids["devbox"]
		if len(caps.Machines) != 2 || !local.Yours || devbox.Yours || !devbox.Eligible || devbox.OS != thisOS() || devbox.Arch == "" || devbox.Cores == 0 || devbox.Limit == 0 || devbox.FreeMemoryGB <= 0 {
			t.Fatalf("%+v", caps.Machines)
		}
		return true
	})
}

func TestAnOSRequirementTravelsWithATaskRelayedThroughTheMac(t *testing.T) {
	other, name := otherOS()
	_, phone, parent := hostRelay(t, true, true)
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"auto"},"requires":{"os":"`+other+`"}}`)
	phone.WaitFor("the relayed task refused", func(m Message) bool {
		if m.Type != "delegation.update" || m.AgentID != parent {
			return false
		}
		var update proto.DelegationUpdate
		if err := json.Unmarshal([]byte(m.Raw), &update); err != nil {
			t.Fatal(err)
		}
		task := update.Delegation
		if task.Status == "working" || task.Status == "completed" {
			t.Fatalf("placed despite the requirement: %+v", task)
		}
		return task.Status == "failed" && strings.Contains(task.Error, "No "+name+" machine can take this task")
	})
}
