package proto

import (
	"slices"
	"strings"
)

const CapShareWork = "share-work.v1"

type MachineTasks struct {
	MachineID  string `json:"machineId"`
	Limit      int    `json:"limit"`
	ThroughMac bool   `json:"throughMac"`
}

type MachineTasksList struct {
	Type  string         `json:"type"`
	Items []MachineTasks `json:"items"`
}

type TaskRequest struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	Caller    string `json:"caller"`
	MachineID string `json:"machineId"`
	ProjectID string `json:"projectId,omitempty"`
	Agent     string `json:"agent"`
	Model     string `json:"model,omitempty"`
	Effort    string `json:"effort,omitempty"`
	Title     string `json:"title"`
	Brief     string `json:"brief"`
	OS        string `json:"os,omitempty"`
}
type TaskResult struct {
	Access      string `json:"access,omitempty"`
	Type        string `json:"type"`
	RequestID   string `json:"requestId"`
	MachineID   string `json:"machineId"`
	MachineName string `json:"machineName"`
	Summary     string `json:"summary"`
	Branch      string `json:"branch,omitempty"`
	Error       string `json:"error,omitempty"`
}

var shareWorkVerbs = map[string]verbDecoder{
	"task.bridge": func(f fields, m *ClientMessage) bool { return f.get("enabled", &m.Enabled) },
	"task.result": func(f fields, m *ClientMessage) bool {
		var r TaskResult
		var values fields
		if !f.get("result", &values) || !values.get("type", &r.Type) || r.Type != "task.result" || !values.get("requestId", &r.RequestID) || !values.get("machineId", &r.MachineID) || !values.get("machineName", &r.MachineName) || !values.get("summary", &r.Summary) || !values.optionalString("access", &r.Access) || !values.optionalString("branch", &r.Branch) || !values.optionalString("error", &r.Error) || !ValidLocalID(r.RequestID) || len(r.RequestID) > 128 || r.Access != "" && !slices.Contains(Accesses, r.Access) || r.Branch != "" && !ValidTaskBranch(r.Branch) {
			return false
		}
		m.TaskResult = &r
		return true
	},
	"machine.tasks.list": func(f fields, m *ClientMessage) bool { return true },
	"machine.tasks.set": func(f fields, m *ClientMessage) bool {
		var p MachineTasks
		var values fields
		if !f.get("settings", &values) || !values.get("machineId", &p.MachineID) || !values.integer("limit", &p.Limit, 1, 32) || !values.get("throughMac", &p.ThroughMac) || p.MachineID == "" && p.ThroughMac {
			return false
		}
		m.MachineTasks = &p
		return true
	},
}

func ValidTaskBranch(branch string) bool {
	const prefix = "zoes/task-"
	if !strings.HasPrefix(branch, prefix) {
		return false
	}
	name := strings.TrimPrefix(branch, prefix)
	if name == "" || len(name) > 128 || strings.HasPrefix(name, "-") {
		return false
	}
	for _, c := range name {
		if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-' || c == '_') {
			return false
		}
	}
	return true
}
