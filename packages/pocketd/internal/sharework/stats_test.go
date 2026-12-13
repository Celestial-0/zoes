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
