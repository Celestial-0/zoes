package wsserver

import (
	"path/filepath"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
	"testing"
)

func TestOnlyACapableOwnerReceivesAndChangesMachinePolicies(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		s.MachinePolicy = machinepolicy.New(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), s.Broker)
	})
	defer p.ws.CloseNow()
	p.send(`{"type":"hello","id":"h","clientId":"test","protocolVersion":3,"caps":["machine-policy.v1"]}`)
	for _, want := range []string{"hello.ok", "agent.list", "machine.policy.list"} {
		if m := p.recv(); m["type"] != want {
			t.Fatalf("%s: %v", want, m)
		}
	}
	p.send(`{"type":"machine.policy.set","id":"s","policy":{"machineId":"","agentsFromOthers":"run","highestAccess":"edits"}}`)
	ack, lists := false, 0
	for !ack || lists < 1 {
		m := p.recv()
		switch m["type"] {
		case "ack":
			ack = true
		case "machine.policy.list":
			lists++
			policies := m["policies"].([]any)
			if len(policies) != 1 || policies[0].(map[string]any)["highestAccess"] != "edits" {
				t.Fatal(m)
			}
		default:
			t.Fatal(m)
		}
	}
}

func TestAnOldClientCannotAnswerAMachineCard(t *testing.T) {
	var s *Server
	_, _, p := local(t, peer.OwnerOf(1), func(server *Server) { s = server })
	defer p.ws.CloseNow()
	p.send(`{"type":"hello","id":"h","clientId":"old","protocolVersion":3}`)
	p.recv()
	p.recv()
	go s.Broker.Ask(t.Context(), proto.PermissionRequest{AgentID: "a", ToolName: "Machine", Detail: proto.ToolDetail{Kind: "other", Name: "Machine"}, Machine: &proto.MachineRequest{MachineID: "vps", Action: "run"}}, "test")
	m := p.recv()
	request := m["request"].(map[string]any)["requestId"].(string)
	p.send(`{"type":"permission.resolve","id":"r","requestId":` + q(request) + `,"decision":"allow"}`)
	if reply := p.recv(); reply["type"] != "error" {
		t.Fatalf("old client approved: %v", reply)
	}
	if len(s.Broker.Open()) != 1 {
		t.Fatal("request closed")
	}
}
