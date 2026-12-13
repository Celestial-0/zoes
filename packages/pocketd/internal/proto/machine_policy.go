package proto

import "slices"

const CapMachinePolicy = "machine-policy.v1"

type MachinePolicy struct {
	MachineID        string `json:"machineId"`
	AgentsFromOthers string `json:"agentsFromOthers"`
	HighestAccess    string `json:"highestAccess"`
}

type MachinePolicyList struct {
	Type     string          `json:"type"`
	Policies []MachinePolicy `json:"policies"`
}

func NewMachinePolicyList(p []MachinePolicy) MachinePolicyList {
	if p == nil {
		p = []MachinePolicy{}
	}
	return MachinePolicyList{"machine.policy.list", p}
}

type MachineRequest struct {
	Bytes       int64  `json:"bytes,omitempty"`
	Files       int    `json:"files,omitempty"`
	MachineID   string `json:"machineId"`
	MachineName string `json:"machineName"`
	Action      string `json:"action"`
	Title       string `json:"title"`
	ProjectID   string `json:"projectId"`
	ProjectName string `json:"projectName"`
	Access      string `json:"access"`
	Worktree    bool   `json:"worktree"`
}

var machinePolicyVerbs = map[string]verbDecoder{
	"machine.policy.list": func(f fields, m *ClientMessage) bool { return true },
	"machine.policy.set": func(f fields, m *ClientMessage) bool {
		var p MachinePolicy
		var fields fields
		if !f.get("policy", &fields) || !fields.get("machineId", &p.MachineID) || !fields.get("agentsFromOthers", &p.AgentsFromOthers) || !fields.get("highestAccess", &p.HighestAccess) || !slices.Contains([]string{"ask", "run", "nothing"}, p.AgentsFromOthers) || !slices.Contains([]string{"ask", "edits", "auto", "full"}, p.HighestAccess) {
			return false
		}
		m.MachinePolicy = &p
		return true
	},
}
