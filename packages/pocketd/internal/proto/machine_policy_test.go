package proto

import "testing"

func init() {
	serverGolden["machine_policy_list"] = NewMachinePolicyList([]MachinePolicy{{MachineID: "", AgentsFromOthers: "nothing", HighestAccess: "ask"}, {MachineID: "vps", AgentsFromOthers: "ask", HighestAccess: "edits"}})
	serverGolden["permission_request_machine"] = NewPermissionRequest(PermissionRequest{RequestID: "r1", AgentID: "a1", ToolName: "Machine", Detail: ToolDetail{Kind: "other", Name: "Machine"}, Machine: &MachineRequest{MachineID: "vps", MachineName: "vps", Action: "run", Title: "Run the Linux tests", ProjectID: "p1", ProjectName: "zoes", Access: "edits", Worktree: true}, Options: []PermissionOption{{ID: "always", Label: "Always for zoes"}}})
}
func init() {
	serverGolden["machine_granted_notice"] = NewAgentStream("a1", 1, Item{ID: "i1", Seq: 1, Ts: 1, Kind: "notice", Text: "Claude can use vps for zoes", Origin: "machine-grant:vps"})
}
func TestMachinePoliciesRejectUnknownValues(t *testing.T) {
	for _, raw := range []string{`{"type":"machine.policy.set","id":"s","policy":{"machineId":"vps","agentsFromOthers":"allow","highestAccess":"full"}}`, `{"type":"machine.policy.set","id":"s","policy":{"machineId":"vps","agentsFromOthers":"run","highestAccess":"settings"}}`} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Fatal(raw)
		}
	}
}
