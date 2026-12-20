package sharework

import (
	"pocketd/internal/sysstat"
	"testing"
)

func TestCPUOrderingUsesTheLastMinuteOfTicks(t *testing.T) {
	rows := []sysstat.Stats{{T: 0, CPU: sysstat.CPU{Total: 100, Busy: 10}}, {T: 60000, CPU: sysstat.CPU{Total: 200, Busy: 60}}, {T: 120000, CPU: sysstat.CPU{Total: 300, Busy: 80}}}
	if got := MinuteCPU(rows); got != 0.2 {
		t.Fatal(got)
	}
	rows[2].Boot = 1
	if got := MinuteCPU(rows); got != 0 {
		t.Fatal(got)
	}
}

func TestTheOSComesFromTheSystemTheMachineNames(t *testing.T) {
	for system, want := range map[string]string{"macOS 15.1": MacOS, "macOS": MacOS, "Ubuntu 24.04 LTS": Linux, "Linux": Linux, "": ""} {
		if got := OS(sysstat.Stats{System: system}); got != want {
			t.Fatalf("%q: %q", system, got)
		}
	}
}
func TestAMachineSeenOnceReportsItsLoadPerCore(t *testing.T) {
	var s Service
	if got := s.Observe("a", sysstat.Stats{T: 1, Cores: 4, Load: [3]float64{3.6}}); got != 0.9 {
		t.Fatal(got)
	}
	if got := s.Observe("b", sysstat.Stats{T: 1, Cores: 2, Load: [3]float64{8}}); got != 1 {
		t.Fatal(got)
	}
	if got := s.Observe("c", sysstat.Stats{T: 1}); got != 0 {
		t.Fatal(got)
	}
}
func TestOnlyMacOSLinuxOrNoOSIsARequirementZoesKnows(t *testing.T) {
	for os, want := range map[string]bool{"": true, MacOS: true, Linux: true, "windows": false, "macOS": false} {
		if KnownOS(os) != want {
			t.Fatal(os)
		}
	}
}
func TestTicksFarFromAMinuteApartGiveWayToTheLoadAverage(t *testing.T) {
	var s Service
	busy := func(ms int64, ticks uint64) sysstat.Stats {
		return sysstat.Stats{T: ms, Cores: 4, Load: [3]float64{4}, CPU: sysstat.CPU{Busy: ticks, Total: ticks}}
	}
	s.Observe("a", busy(0, 0))
	if got := s.Observe("a", sysstat.Stats{T: 5, Cores: 4, Load: [3]float64{4}, CPU: sysstat.CPU{Total: 1}}); got != 1 {
		t.Fatal("milliseconds apart", got)
	}
	s.Observe("b", busy(0, 0))
	if got := s.Observe("b", sysstat.Stats{T: 3600000, Cores: 4, Load: [3]float64{4}, CPU: sysstat.CPU{Busy: 10, Total: 100}}); got != 1 {
		t.Fatal("an hour apart", got)
	}
	s.Observe("c", sysstat.Stats{T: 0, Cores: 4, Load: [3]float64{4}})
	if got := s.Observe("c", sysstat.Stats{T: 60000, Cores: 4, Load: [3]float64{4}, CPU: sysstat.CPU{Busy: 20, Total: 100}}); got != 0.2 {
		t.Fatal("a minute apart", got)
	}
}
func TestARebootBetweenReadingsGivesWayToTheLoadAverage(t *testing.T) {
	var s Service
	s.Observe("a", sysstat.Stats{T: 0, Boot: 1, Cores: 4, CPU: sysstat.CPU{Busy: 900, Total: 1000}})
	if got := s.Observe("a", sysstat.Stats{T: 60000, Boot: 2, Cores: 4, Load: [3]float64{4}, CPU: sysstat.CPU{Busy: 10, Total: 100}}); got != 1 {
		t.Fatal(got)
	}
}
