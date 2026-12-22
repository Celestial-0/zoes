package sharework

import "testing"

func ready(id string, free uint64) Machine {
	return Machine{ID: id, Online: true, Allowed: true, SignedIn: true, Project: true, Free: free, Limit: 4}
}

func TestPlacementDropsEveryMachineThatCannotTakeTheTask(t *testing.T) {
	for _, change := range []func(*Machine){func(m *Machine) { m.Online = false }, func(m *Machine) { m.Allowed = false }, func(m *Machine) { m.SignedIn = false }, func(m *Machine) { m.Project = false }, func(m *Machine) { m.Running = m.Limit }, func(m *Machine) { m.HighPressure = true }} {
		bad := ready("bad", 100*AgentMemory)
		change(&bad)
		got, ok := Place([]Machine{bad, ready("good", 2*AgentMemory)}, "caller")
		if !ok || got != "good" {
			t.Fatalf("%q %v", got, ok)
		}
	}
}
func TestPlacementOrdersByFreeMemoryThenOneMinuteCPU(t *testing.T) {
	a, b := ready("a", 8*AgentMemory), ready("b", 9*AgentMemory)
	if got, _ := Place([]Machine{a, b}, "other"); got != "b" {
		t.Fatal(got)
	}
	a.Free = b.Free
	a.CPU = 0.1
	b.CPU = 0.9
	if got, _ := Place([]Machine{b, a}, "other"); got != "a" {
		t.Fatal(got)
	}
}
func TestPlacementStaysOnTheCallerWhenItIsAboutAsFree(t *testing.T) {
	a, b := ready("caller", 90*AgentMemory), ready("b", 100*AgentMemory)
	if got, _ := Place([]Machine{b, a}, "caller"); got != "caller" {
		t.Fatal(got)
	}
	a.Free = 89 * AgentMemory
	if got, _ := Place([]Machine{a, b}, "caller"); got != "b" {
		t.Fatal(got)
	}
}
func TestTenPlacementsCountAtOnceAndRespectEveryLimit(t *testing.T) {
	ms := []Machine{ready("a", 16*AgentMemory), ready("b", 16*AgentMemory), ready("c", 16*AgentMemory)}
	ms[0].Limit = 2
	for range 10 {
		id, ok := Place(ms, "other")
		if !ok {
			t.Fatal("queued too soon")
		}
		for i := range ms {
			if ms[i].ID == id {
				ms[i].Running++
				ms[i].Reserved++
			}
		}
	}
	for _, m := range ms {
		if m.Running != m.Limit {
			t.Fatalf("%+v", ms)
		}
	}
	if _, ok := Place(ms, "other"); ok {
		t.Fatal("exceeded a limit")
	}
}
func TestTheMemoryDefaultStaysWithinTheStepperBounds(t *testing.T) {
	for _, v := range []struct {
		mem  uint64
		want int
	}{{0, 1}, {AgentMemory, 1}, {8 * AgentMemory, 8}, {100 * AgentMemory, 32}} {
		if got := DefaultLimit(v.mem); got != v.want {
			t.Fatalf("%d != %d", got, v.want)
		}
	}
}

func TestAHostNeedsTheToggleAndTheTargetsPermission(t *testing.T) {
	for _, tc := range []struct {
		on     bool
		policy string
		want   bool
	}{{false, "run", false}, {true, "nothing", false}, {true, "ask", true}, {true, "run", true}} {
		if got := HostMayRequest(tc.on, tc.policy); got != tc.want {
			t.Fatal(tc, got)
		}
	}
}

func TestPlacementPassesOverACPUSaturatedMachineWithMoreFreeMemory(t *testing.T) {
	busy, idle := ready("busy", 64*AgentMemory), ready("idle", 4*AgentMemory)
	busy.CPU, idle.CPU = 0.98, 0.05
	if got, _ := Place([]Machine{busy, idle}, "other"); got != "idle" {
		t.Fatal(got)
	}
	idle.CPU = 0.95
	if got, _ := Place([]Machine{idle, busy}, "other"); got != "busy" {
		t.Fatal(got)
	}
}
func TestPlacementLeavesASaturatedCallerForAnIdleMachine(t *testing.T) {
	caller, idle := ready("caller", 100*AgentMemory), ready("idle", 100*AgentMemory)
	caller.CPU = 0.97
	if got, _ := Place([]Machine{caller, idle}, "caller"); got != "idle" {
		t.Fatal(got)
	}
}
