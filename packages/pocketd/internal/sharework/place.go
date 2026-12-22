package sharework

import (
	"cmp"
	"math"

	"pocketd/internal/sysstat"
)

const (
	AgentMemory                  uint64 = 2 << 30
	CallerMemoryTolerancePercent        = 10
	// SaturatedCPU is the one-minute busy share past which a Machine goes last, whatever memory it has free.
	SaturatedCPU = 0.9
)

type Machine struct {
	ID                                               string
	Online, Allowed, SignedIn, Project, HighPressure bool
	Free                                             uint64
	CPU                                              float64
	Running, Reserved, Limit                         int
}

func DefaultLimit(memory uint64) int { return int(max(1, min(32, memory/AgentMemory))) }

func (m Machine) eligible() bool {
	return m.Online && m.Allowed && m.SignedIn && m.Project && !m.HighPressure
}
func (m Machine) available() uint64 {
	return m.Free - min(m.Free, uint64(max(0, m.Reserved))*AgentMemory)
}

func (m Machine) saturated() bool { return m.CPU >= SaturatedCPU }

func (m Machine) before(o *Machine) bool {
	if m.saturated() != o.saturated() {
		return o.saturated()
	}
	return m.available() > o.available() || m.available() == o.available() && (m.CPU < o.CPU || m.CPU == o.CPU && cmp.Compare(m.ID, o.ID) < 0)
}

func Place(machines []Machine, caller string) (string, bool) {
	var best, local *Machine
	for i := range machines {
		m := &machines[i]
		if !m.eligible() || m.Running >= m.Limit {
			continue
		}
		if m.ID == caller {
			local = m
		}
		if best == nil || m.before(best) {
			best = m
		}
	}
	if best == nil {
		return "", false
	}
	if local != nil && local.saturated() == best.saturated() && local.available() >= best.available()-best.available()*CallerMemoryTolerancePercent/100 {
		return local.ID, true
	}
	return best.ID, true
}

// MachineInfo is a Machine as an agent sees it, to judge how many pieces to cut work into; auto still picks where.
type MachineInfo struct {
	// EnvironmentID is "" for the Machine this pocketd runs on: leaving environmentId out runs there.
	EnvironmentID string  `json:"environmentId,omitempty"`
	Name          string  `json:"name"`
	System        string  `json:"system"`
	OS            string  `json:"os"`
	Arch          string  `json:"arch,omitempty"`
	Cores         int     `json:"cores"`
	FreeMemoryGB  float64 `json:"freeMemoryGB"`
	CPUPercent    int     `json:"cpuPercent"`
	Running       int     `json:"running"`
	Limit         int     `json:"limit"`
	Eligible      bool    `json:"eligible"`
	Yours         bool    `json:"yours,omitempty"`
}

func Info(m Machine, st sysstat.Stats, name string, yours bool) MachineInfo {
	return MachineInfo{EnvironmentID: m.ID, Name: name, System: st.System, OS: OS(st), Arch: st.Arch, Cores: st.Cores,
		FreeMemoryGB: math.Round(float64(m.available())/(1<<30)*10) / 10, CPUPercent: int(math.Round(m.CPU * 100)), Running: m.Running, Limit: m.Limit,
		Eligible: m.eligible(), Yours: yours}
}
