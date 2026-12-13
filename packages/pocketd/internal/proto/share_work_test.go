package proto

import "testing"

func init() {
	serverGolden["task_request"] = TaskRequest{Type: "task.request", RequestID: "task1", Caller: "a1", MachineID: "this-mac", ProjectID: "/srv/chosen", Agent: "claude", Title: "Linux tests", Brief: "Run the tests"}
	serverGolden["machine_tasks_list"] = MachineTasksList{Type: "machine.tasks.list", Items: []MachineTasks{{MachineID: "", Limit: 4}, {MachineID: "vps", Limit: 8, ThroughMac: true}}}
	serverGolden["permission_request_task_bundle"] = NewPermissionRequest(PermissionRequest{RequestID: "r1", AgentID: "a1", ToolName: "Machine", Detail: ToolDetail{Kind: "other", Name: "Machine"}, Machine: &MachineRequest{MachineID: "vps", MachineName: "vps", Action: "send", Title: "Run Linux tests", ProjectID: "p1", ProjectName: "zoes", Access: "edits", Worktree: true, Bytes: 60 * 1024 * 1024, Files: 4}})
	serverGolden["delegation_update_shared"] = NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "vps/a2", Title: "Desktop tests", Agent: "claude", Status: "completed", CreatedAt: 1, SettledAt: 2, EnvironmentID: "vps", MachineName: "vps", PlacedAuto: true, ResultBranch: "zoes/task-desktop-tests"})
}
func TestTaskSettingsRejectLimitsOutsideTheStepper(t *testing.T) {
	for _, raw := range []string{`{"type":"machine.tasks.set","id":"s","settings":{"machineId":"vps","limit":0,"throughMac":false}}`, `{"type":"machine.tasks.set","id":"s","settings":{"machineId":"vps","limit":33,"throughMac":false}}`, `{"type":"machine.tasks.set","id":"s","settings":{"machineId":"vps","limit":1.5,"throughMac":false}}`, `{"type":"machine.tasks.set","id":"s","settings":{"machineId":"","limit":4,"throughMac":true}}`} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Fatal(raw)
		}
	}
}

func TestTaskResultsCannotSupplyAnArbitraryRefOrPath(t *testing.T) {
	for _, branch := range []string{"main", "zoes/task-../main", "zoes/task-a:b", "zoes/task-a/b", "zoes/task--all", "refs/heads/zoes/task-test"} {
		if ValidTaskBranch(branch) {
			t.Fatal(branch)
		}
	}
	if !ValidTaskBranch("zoes/task-desktop-tests") {
		t.Fatal("valid branch refused")
	}
}
