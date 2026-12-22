package sharework

import (
	"sync"
	"testing"

	"pocketd/internal/proto"
	"pocketd/internal/statedb"
	"pocketd/internal/sysstat"
)

func service(t *testing.T) *Service {
	t.Helper()
	db, err := statedb.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	return New(db)
}

func TestSimultaneousTasksReserveBeforeTheNextPlacement(t *testing.T) {
	s := service(t)
	ms := []Machine{ready("a", 16*AgentMemory), ready("b", 16*AgentMemory), ready("c", 16*AgentMemory)}
	ms[0].Limit = 2
	var wg sync.WaitGroup
	for i := range 10 {
		wg.Go(func() {
			_, _, err := s.Reserve(string(rune('a'+i)), "auto", "caller", ms)
			if err != nil {
				t.Error(err)
			}
		})
	}
	wg.Wait()
	for _, m := range ms {
		var n int
		if err := s.db.QueryRow(`SELECT COUNT(*) FROM task_placements WHERE machine_id=? AND state='placed'`, m.ID).Scan(&n); err != nil {
			t.Fatal(err)
		}
		if n != m.Limit {
			t.Fatalf("%s has %d tasks, want %d", m.ID, n, m.Limit)
		}
	}
}
func TestFullMachinesKeepAPersistentFIFOQueue(t *testing.T) {
	s := service(t)
	m := ready("a", 4*AgentMemory)
	m.Limit = 1
	if _, ok, err := s.Reserve("first", "auto", "caller", []Machine{m}); err != nil || !ok {
		t.Fatal(ok, err)
	}
	for _, id := range []string{"second", "third"} {
		if _, ok, err := s.Reserve(id, "auto", "caller", []Machine{m}); err != nil || ok {
			t.Fatal(ok, err)
		}
	}
	if err := s.Release("first"); err != nil {
		t.Fatal(err)
	}
	s = New(s.db)
	if _, ok, err := s.Reserve("third", "auto", "caller", []Machine{m}); err != nil || ok {
		t.Fatal("jumped the queue", ok, err)
	}
	if _, ok, err := s.Reserve("second", "auto", "caller", []Machine{m}); err != nil || !ok {
		t.Fatal(ok, err)
	}
}
func TestOnlyValidLimitsPersistAndHostForwardingStartsOff(t *testing.T) {
	s := service(t)
	p, err := s.Get("vps", 8*AgentMemory)
	if err != nil || p.Limit != 8 || p.ThroughMac {
		t.Fatal(p, err)
	}
	for _, n := range []int{0, 33} {
		if err := s.Set(proto.MachineTasks{MachineID: "vps", Limit: n}, "owner"); err == nil {
			t.Fatal("invalid limit")
		}
	}
	p.Limit, p.ThroughMac = 3, true
	if err := s.Set(p, "owner"); err != nil {
		t.Fatal(err)
	}
	got, err := New(s.db).Get("vps", 0)
	if err != nil || got != p {
		t.Fatal(got, err)
	}
}

func TestACancelledTaskCannotTakeAQueueSlotLater(t *testing.T) {
	s := service(t)
	m := ready("a", AgentMemory)
	m.Running = m.Limit
	if _, ok, err := s.Reserve("cancelled", "auto", "caller", []Machine{m}); err != nil || ok {
		t.Fatal(ok, err)
	}
	if !s.Waiting("cancelled") {
		t.Fatal("not persisted")
	}
	if err := s.Release("cancelled"); err != nil {
		t.Fatal(err)
	}
	m.Running = 0
	if _, _, err := s.Reserve("cancelled", "auto", "caller", []Machine{m}); err == nil {
		t.Fatal("cancelled task launched")
	}
}

func TestRestartingReleasesRelayPlacementsWithoutLiveRequests(t *testing.T) {
	s := service(t)
	m := ready("a", AgentMemory)
	m.Limit = 1
	if _, ok, err := s.Reserve("through-host-running", "auto", "caller", []Machine{m}); err != nil || !ok {
		t.Fatal(ok, err)
	}
	if _, ok, err := s.Reserve("through-host-queued", "auto", "caller", []Machine{m}); err != nil || ok {
		t.Fatal(ok, err)
	}
	if _, ok, err := s.Reserve("local-queued", "auto", "caller", []Machine{m}); err != nil || ok {
		t.Fatal(ok, err)
	}
	s = New(s.db)
	if err := s.ReconcileRelays(); err != nil {
		t.Fatal(err)
	}
	if !s.Waiting("local-queued") {
		t.Fatal("lost the recoverable local task")
	}
	if _, ok, err := s.Reserve("local-queued", "auto", "caller", []Machine{m}); err != nil || !ok {
		t.Fatalf("abandoned relay placements block the FIFO: placed=%v, err=%v", ok, err)
	}
}

func TestTheMachineListCountsTasksAlreadyPlaced(t *testing.T) {
	s := service(t)
	ms := []Machine{ready("a", 16*AgentMemory)}
	for _, id := range []string{"t1", "t2"} {
		if _, ok, err := s.Reserve(id, "auto", "caller", ms); !ok || err != nil {
			t.Fatal(ok, err)
		}
	}
	got, err := s.WithPlaced(ms)
	if err != nil || got[0].Running != 2 || ms[0].Running != 0 {
		t.Fatalf("%+v %v", got, err)
	}
	if info := Info(got[0], sysstat.Stats{}, "a", false); info.Running != 2 || info.FreeMemoryGB != 28 {
		t.Fatalf("%+v", info)
	}
}
