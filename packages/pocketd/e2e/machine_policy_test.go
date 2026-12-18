//go:build unix

package e2e

import (
	"encoding/json"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
)

func setMachinePolicy(p *Phone, agents, access string) {
	p.Send(map[string]any{"type": "machine.policy.set", "id": "policy", "policy": proto.MachinePolicy{MachineID: "devbox", AgentsFromOthers: agents, HighestAccess: access}})
	p.WaitFor("policy saved", func(m Message) bool { return m.Type == "ack" && m.ID == "policy" })
}
func machineCard(p *Phone, action string) proto.PermissionRequest {
	p.t.Helper()
	return machineCardWithin(p, 10*time.Second, action)
}
func machineCardWithin(p *Phone, d time.Duration, action string) proto.PermissionRequest {
	p.t.Helper()
	m := p.WaitWithin(d, "machine permission card", func(m Message) bool {
		var f struct {
			Request proto.PermissionRequest `json:"request"`
		}
		json.Unmarshal([]byte(m.Raw), &f)
		return m.Type == "permission.request" && f.Request.Machine != nil && f.Request.Machine.Action == action
	})
	var f struct {
		Request proto.PermissionRequest `json:"request"`
	}
	json.Unmarshal([]byte(m.Raw), &f)
	return f.Request
}
func answerMachine(p *Phone, r proto.PermissionRequest, decision string) {
	p.Send(map[string]any{"type": "permission.resolve", "id": "machine-answer", "requestId": r.RequestID, "decision": decision})
	p.WaitFor("machine approval accepted", func(m Message) bool { return m.Type == "ack" && m.ID == "machine-answer" })
}
func TestAnAgentCannotStartOnAskUntilTheUserAllowsTheCard(t *testing.T) {
	mac, host := linkedHost(t)
	owner := mac.Owner(proto.CapMachinePolicy)
	setMachinePolicy(owner, "ask", "edits")
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","title":"Run the Linux tests","target":{"environmentId":"devbox"}}`)
	card := machineCard(owner, "run")
	if card.Machine.MachineName != "devbox" || card.Machine.Title != "Run the Linux tests" {
		t.Fatalf("%+v", card.Machine)
	}
	var list proto.AgentList
	json.Unmarshal([]byte(host.Owner().WaitFor("no host session before approval", func(m Message) bool { return m.Type == "agent.list" }).Raw), &list)
	if len(list.Agents) != 0 {
		t.Fatalf("started before approval: %+v", list.Agents)
	}
	answerMachine(owner, card, "allow")
	task := hostTask(mac, phone, parent, 1, "working")
	if a, ok := hostAgent(t, host, task.ChildID); !ok || a.Access != "ask" {
		t.Fatalf("caller access exceeded: %+v", a)
	}
}
func TestAClientWithoutMachineCardsGetsARefusal(t *testing.T) {
	mac, _ := linkedHost(t)
	owner := mac.Owner(proto.CapMachinePolicy)
	setMachinePolicy(owner, "ask", "full")
	owner.ws.CloseNow()
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"devbox"}}`)
	phone.WaitFor("fail closed", saysAbout(parent, "forbidden", "supports machine permission cards"))
}
func TestAFullCallerCannotLaunchAboveTheMachineHighestAccess(t *testing.T) {
	mac, host := linkedHost(t)
	owner := mac.Owner(proto.CapMachinePolicy)
	setMachinePolicy(owner, "run", "edits")
	phone, parent := chatOn(t, mac, mac.Owner(proto.CapLaunch, proto.CapOrchestrator), map[string]any{"chat": true, "access": "full"})
	phone.Prompt(parent, `mcp delegate_task {"task":"hang","target":{"environmentId":"devbox"}}`)
	task := hostTask(mac, phone, parent, 1, "working")
	if a, ok := hostAgent(t, host, task.ChildID); !ok || a.Access != "edits" {
		t.Fatalf("machine access exceeded: %+v", a)
	}
}
func TestUnlinkCannotRemoveAMachineWithoutItsOwnCard(t *testing.T) {
	mac, _ := linkedHost(t)
	owner := mac.Owner(proto.CapMachinePolicy)
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp zoes_environment_unlink {"environmentId":"devbox"}`)
	card := machineCard(owner, "unlink")
	if saved, err := savedHosts(mac.Home); err != nil || len(saved) != 1 {
		t.Fatalf("removed before approval: %v %v", saved, err)
	}
	answerMachine(owner, card, "deny")
	phone.WaitFor("unlink denied", saysAbout(parent, "Machine request denied"))
	if saved, err := savedHosts(mac.Home); err != nil || len(saved) != 1 {
		t.Fatalf("removed after denial: %v %v", saved, err)
	}
	phone.Prompt(parent, `mcp zoes_environment_unlink {"environmentId":"devbox"}`)
	answerMachine(owner, machineCard(owner, "unlink"), "allow")
	phone.WaitFor("unlink approved", saysAbout(parent, `"removed":true`))
	if saved, err := savedHosts(mac.Home); err != nil || len(saved) != 0 {
		t.Fatalf("not removed: %v %v", saved, err)
	}
}
func TestNothingHidesAMachineFromTheAgentList(t *testing.T) {
	mac, _ := linkedHost(t)
	owner := mac.Owner(proto.CapMachinePolicy)
	setMachinePolicy(owner, "nothing", "full")
	phone, parent := phoneChat(t, mac)
	phone.Prompt(parent, `mcp zoes_environment_links {}`)
	phone.WaitFor("no machines", func(m Message) bool {
		return saysAbout(parent, `"links":[]`)(m) && !strings.Contains(m.Raw, `\"environmentId\":\"devbox\"`)
	})
}
