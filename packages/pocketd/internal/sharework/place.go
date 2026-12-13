package sharework

import "cmp"

const (
	AgentMemory                  uint64 = 2 << 30
	CallerMemoryTolerancePercent        = 10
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
		if best == nil || m.available() > best.available() || m.available() == best.available() && (m.CPU < best.CPU || m.CPU == best.CPU && cmp.Compare(m.ID, best.ID) < 0) {
			best = m
		}
	}
	if best == nil {
		return "", false
	}
	if local != nil && local.available() >= best.available()-best.available()*CallerMemoryTolerancePercent/100 {
		return local.ID, true
	}
	return best.ID, true
}
