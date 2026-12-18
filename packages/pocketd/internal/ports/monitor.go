package ports

import (
	"context"
	"log"
	"maps"
	"os"
	"slices"
	"sync"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proc"
	"pocketd/internal/proto"
)

const (
	every     = 2 * time.Second
	stopGrace = 3 * time.Second
)

// Monitor keeps what the Terminals' processes listen on and tells subscribers when it changes.
type Monitor struct {
	roots func() map[int]string
	scan  func(map[int]string, bool) ([]proto.Port, error)
	mine  func() ([]proto.Port, error)
	hub   *hub.Hub

	mu   sync.Mutex
	last []proto.Port
}

func NewMonitor(roots func() map[int]string) *Monitor {
	return &Monitor{roots: roots, scan: scan, mine: mine, hub: hub.New()}
}

// Subscribe takes each new ports.list.
func (m *Monitor) Subscribe() (<-chan []byte, func()) { return m.hub.Subscribe() }

// Last is what the latest scan found.
func (m *Monitor) Last() []proto.Port {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.last
}

// List scans now, telling subscribers when the ports changed. A scan that fails keeps the last.
func (m *Monitor) List() []proto.Port {
	m.mu.Lock()
	defer m.mu.Unlock()
	found, err := m.scan(m.roots(), true)
	if err != nil {
		log.Printf("ports: %v", err)
		return m.last
	}
	if !slices.EqualFunc(found, m.last, same) {
		m.hub.Publish(proto.NewPortList("", found))
	}
	m.last = found
	return found
}

// Fresh only returns verified listeners for Stop. Discovery hints and
// cached results cannot authorize it.
func (m *Monitor) Fresh() ([]proto.Port, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.scan(m.roots(), false)
}

// Dialable is what port.dial may reach on port, scanned now: the Terminals' listeners when one holds it, so another
// program of the user on the same number (AirPlay holds 5000 on macOS) can't shadow a dev server, else every listener
// of this user but pocketd itself. A root pocketd keeps to the Terminals.
func (m *Monitor) Dialable(port int) ([]proto.Port, error) {
	ports, err := m.Fresh()
	if err != nil || os.Getuid() == 0 || slices.ContainsFunc(ports, func(p proto.Port) bool { return p.Port == port }) {
		return ports, err
	}
	return m.mine()
}

func same(a, b proto.Port) bool {
	return a.Pid == b.Pid && a.Port == b.Port && a.Address == b.Address && a.TerminalID == b.TerminalID && a.StartedAt == b.StartedAt && a.Cwd == b.Cwd
}

// Run scans until ctx ends, while anyone follows the ports; a ports.list scans for itself.
func (m *Monitor) Run(ctx context.Context) {
	t := time.NewTicker(every)
	defer t.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-t.C:
			if m.hub.Len() > 0 {
				m.List()
			}
		}
	}
}

// Stop ends the process group of the listener pid, or its own tree when it shares its Terminal's group; false when pid listens on nothing the Terminals started.
func (m *Monitor) Stop(pid int) bool {
	ports, err := m.Fresh()
	if err != nil {
		return false
	}
	i := slices.IndexFunc(ports, func(p proto.Port) bool { return p.Pid == pid })
	if i < 0 {
		return false
	}
	roots := m.roots()
	found := []int{pid}
	if procs, err := proc.Table(); err == nil {
		found = reach(pid, ports[i].Pgid, procs, roots)
	}
	proc.Kill(targets(pid, found, roots), stopGrace)
	return true
}

// reach is the listener pid's process group, when the group is only the listener, what it started and what started it.
// A group that also holds anything else, as a Terminal's own group or an agent running its commands in its own group
// does, is shared, so there it is only pid and its descendants.
func reach(pid, pgid int, procs []proc.Entry, roots map[int]string) []int {
	table := map[int]proc.Entry{}
	for _, p := range procs {
		// Kill takes a zombie for alive, so one would hold Stop for all of stopGrace.
		if !p.Zombie {
			table[p.Pid] = p
		}
	}
	mine := owned(table, map[int]string{pid: ""})
	above := map[int]bool{}
	for p, n := table[pid].Ppid, 0; p > 1 && n < len(table); p, n = table[p].Ppid, n+1 {
		above[p] = true
	}
	maps.DeleteFunc(table, func(_ int, p proc.Entry) bool { return p.Pgrp != pgid })
	_, root := roots[pgid]
	others := slices.ContainsFunc(slices.Collect(maps.Keys(table)), func(p int) bool {
		_, in := mine[p]
		return !in && !above[p]
	})
	if root && pid != pgid || others {
		return slices.Sorted(maps.Keys(mine))
	}
	return slices.Sorted(maps.Keys(table))
}

// targets are the processes a stop of pid ends: those in reach, sparing pocketd and, unless it is the listener, a
// Terminal's own process, so that stopping a server never closes its Terminal.
func targets(pid int, group []int, roots map[int]string) []int {
	return slices.DeleteFunc(group, func(p int) bool {
		_, root := roots[p]
		return p <= 1 || p == os.Getpid() || root && p != pid
	})
}
