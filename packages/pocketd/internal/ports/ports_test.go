package ports

import (
	"errors"
	"net/netip"
	"os"
	"slices"
	"testing"

	"pocketd/internal/proc"
	"pocketd/internal/proto"
)

func TestOnlyProcessesUnderATerminalsRootAreOwned(t *testing.T) {
	table := map[int]proc.Entry{
		10: {Pid: 10, Ppid: 1},
		11: {Pid: 11, Ppid: 10},
		12: {Pid: 12, Ppid: 11},
		20: {Pid: 20, Ppid: 1},
	}
	got := owned(table, map[int]string{10: "t1"})
	if len(got) != 3 || got[10] != "t1" || got[11] != "t1" || got[12] != "t1" {
		t.Fatalf("owned = %v", got)
	}
}

func TestAServersForksAndSecondAddressShowAsOnePort(t *testing.T) {
	v4, v6 := netip.MustParseAddr("0.0.0.0"), netip.MustParseAddr("::")
	table := map[int]proc.Entry{11: {Pid: 11, Ppid: 10, Pgrp: 11}, 12: {Pid: 12, Ppid: 11, Pgrp: 11}, 13: {Pid: 13, Ppid: 10, Pgrp: 13}}
	got := list([]listener{{12, 8000, v4}, {13, 3000, v6}, {11, 8000, v6}, {11, 8000, v4}, {12, 8000, v6}}, table,
		map[int]string{11: "t1", 12: "t1", 13: "t1"})
	want := []proto.Port{
		{Pid: 13, Pgid: 13, Port: 3000, Address: "::", TerminalID: "t1"},
		{Pid: 11, Pgid: 11, Port: 8000, Address: "0.0.0.0", TerminalID: "t1"},
	}
	if !slices.EqualFunc(got, want, same) || got[0].Pgid != 13 || got[1].Pgid != 11 {
		t.Fatalf("list = %+v", got)
	}
}

func TestAPortOnSeveralAddressesShowsTheOneLocalhostReaches(t *testing.T) {
	lan, loopback := netip.MustParseAddr("192.168.1.5"), netip.MustParseAddr("::1")
	got := list([]listener{{11, 8000, lan}, {11, 8000, loopback}}, map[int]proc.Entry{11: {Pid: 11}}, nil)
	if len(got) != 1 || got[0].Address != "::1" {
		t.Fatalf("list = %+v", got)
	}
}

func TestSubscribersHearOfPortsOnlyWhenTheyChange(t *testing.T) {
	var found []proto.Port
	m := NewMonitor(func() map[int]string { return nil })
	m.scan = func(map[int]string, bool) ([]proto.Port, error) { return found, nil }
	msgs, stop := m.Subscribe()
	defer stop()
	one := []proto.Port{{Pid: 11, Port: 8000}}
	for _, step := range [][]proto.Port{nil, one, one, nil} {
		found = step
		m.List()
	}
	var got []string
	for len(msgs) > 0 {
		got = append(got, string(<-msgs))
	}
	want := []string{
		`{"type":"ports.list","ports":[{"pid":11,"pgid":0,"port":8000,"address":"","terminalId":"","cwd":"","argv":null,"startedAt":0}]}`,
		`{"type":"ports.list","ports":[]}`,
	}
	if !slices.Equal(got, want) {
		t.Fatalf("pushed %q", got)
	}
}

func TestAFailedScanKeepsTheListButIsNotFresh(t *testing.T) {
	var fails error
	m := NewMonitor(func() map[int]string { return nil })
	m.scan = func(map[int]string, bool) ([]proto.Port, error) { return []proto.Port{{Pid: 11, Port: 8000}}, fails }
	m.List()
	fails = errors.New("no process table")
	if got := m.List(); len(got) != 1 {
		t.Errorf("list = %+v", got)
	}
	if got, err := m.Fresh(); err == nil {
		t.Errorf("fresh = %+v", got)
	}
}

func TestAStopInTheTerminalsOwnGroupReachesOnlyTheListenerAndItsDescendants(t *testing.T) {
	roots := map[int]string{10: "t1"}
	procs := []proc.Entry{{Pid: 10, Ppid: 1, Pgrp: 10}, {Pid: 11, Ppid: 10, Pgrp: 10}, {Pid: 12, Ppid: 10, Pgrp: 10}, {Pid: 13, Ppid: 12, Pgrp: 10},
		{Pid: 20, Ppid: 10, Pgrp: 20}, {Pid: 21, Ppid: 20, Pgrp: 20}}
	if got := reach(12, 10, procs, roots); !slices.Equal(got, []int{12, 13}) {
		t.Fatalf("sharing the root's group: %v", got)
	}
	if got := reach(21, 20, procs, roots); !slices.Equal(got, []int{20, 21}) {
		t.Fatalf("a group of its own: %v", got)
	}
	if got := reach(10, 10, procs, roots); !slices.Equal(got, []int{10, 11, 12, 13}) {
		t.Fatalf("a Terminal that is the server: %v", got)
	}
}

func TestAStopInAGroupHoldingWhatTheListenerDidNotStartReachesOnlyItsOwnTree(t *testing.T) {
	roots := map[int]string{10: "t1"}
	procs := []proc.Entry{{Pid: 10, Ppid: 1, Pgrp: 10}, {Pid: 30, Ppid: 10, Pgrp: 30}, {Pid: 31, Ppid: 30, Pgrp: 30}, {Pid: 32, Ppid: 31, Pgrp: 30},
		{Pid: 33, Ppid: 30, Pgrp: 30}}
	if got := reach(31, 30, procs, roots); !slices.Equal(got, []int{31, 32}) {
		t.Fatalf("beside the agent that ran it: %v", got)
	}
}

func TestAStopLeavesZombiesOutOfReach(t *testing.T) {
	roots := map[int]string{10: "t1"}
	procs := []proc.Entry{{Pid: 10, Ppid: 1, Pgrp: 10}, {Pid: 11, Ppid: 10, Pgrp: 10}, {Pid: 12, Ppid: 11, Pgrp: 10, Zombie: true},
		{Pid: 20, Ppid: 10, Pgrp: 20}, {Pid: 21, Ppid: 20, Pgrp: 20, Zombie: true}}
	if got := reach(11, 10, procs, roots); !slices.Equal(got, []int{11}) {
		t.Fatalf("sharing the root's group: %v", got)
	}
	if got := reach(20, 20, procs, roots); !slices.Equal(got, []int{20}) {
		t.Fatalf("a group of its own: %v", got)
	}
}

func TestAServerLeftBehindGoesWithTheScriptThatStartedItButNotWithItsTmux(t *testing.T) {
	// 50 is pnpm, 51 wrangler, 52 the esbuild and 53 the listener it runs; 60 is tmux, 61 a server in one of its panes.
	procs := []proc.Entry{{Pid: 50, Ppid: 1, Pgrp: 50}, {Pid: 51, Ppid: 50, Pgrp: 50}, {Pid: 52, Ppid: 51, Pgrp: 50}, {Pid: 53, Ppid: 51, Pgrp: 50},
		{Pid: 60, Ppid: 1, Pgrp: 60}, {Pid: 61, Ppid: 60, Pgrp: 61}, {Pid: 62, Ppid: 60, Pgrp: 62}}
	all := func(int) bool { return true }
	if got := launched(53, procs, all); !slices.Equal(got, []int{50, 51, 52, 53}) {
		t.Fatalf("started by a script: %v", got)
	}
	if got := launched(61, procs, all); !slices.Equal(got, []int{61}) {
		t.Fatalf("in tmux: %v", got)
	}
	if got := launched(53, procs, func(pid int) bool { return pid != 50 }); !slices.Equal(got, []int{51, 52, 53}) {
		t.Fatalf("started from another folder: %v", got)
	}
	if got := launched(53, procs, func(pid int) bool { return pid != 52 }); !slices.Equal(got, []int{50, 51, 53}) {
		t.Fatalf("beside a job in another folder: %v", got)
	}
}

func TestAStopSparesTheTerminalsOwnProcessAndPocketd(t *testing.T) {
	roots := map[int]string{10: "t1"}
	if got := targets(11, []int{1, 10, 11, 12, os.Getpid()}, roots); !slices.Equal(got, []int{11, 12}) {
		t.Fatalf("targets = %v", got)
	}
	if got := targets(10, []int{10, 12}, roots); !slices.Equal(got, []int{10, 12}) {
		t.Fatalf("a Terminal that is the server: %v", got)
	}
}

func TestATerminalsServerIsDialledEvenWhenAnotherProgramHoldsItsPort(t *testing.T) {
	flask := proto.Port{Pid: 10, Port: 5000, Address: "127.0.0.1", TerminalID: "t1"}
	airplay := []proto.Port{{Pid: 20, Port: 5000, Address: "0.0.0.0"}, {Pid: 20, Port: 7000, Address: "0.0.0.0"}}
	m := &Monitor{
		roots: func() map[int]string { return map[int]string{1: "t1"} },
		scan:  func(map[int]string, bool) ([]proto.Port, error) { return []proto.Port{flask}, nil },
		mine:  func() ([]proto.Port, error) { return append([]proto.Port{flask}, airplay...), nil },
	}
	if os.Getuid() == 0 {
		t.Skip("a root pocketd keeps to the Terminals")
	}
	if got, err := m.Dialable(5000); err != nil || len(got) != 1 || got[0].Pid != flask.Pid {
		t.Fatalf("port 5000: %v, %v", got, err)
	}
	if got, err := m.Dialable(7000); err != nil || len(got) != 3 {
		t.Fatalf("port 7000: %v, %v", got, err)
	}
}
