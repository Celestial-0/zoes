// Package ports finds the TCP ports the processes under pocketd's Terminals listen on.
package ports

import (
	"cmp"
	"maps"
	"net/netip"
	"slices"

	"pocketd/internal/proc"
	"pocketd/internal/proto"
)

// listener is one listening TCP socket a process holds.
type listener struct {
	pid, port int
	addr      netip.Addr
}

// Scan lists the ports the processes of the Terminals in roots listen on, roots mapping each Terminal's root pid to
// its ID.
func Scan(roots map[int]string) ([]proto.Port, error) {
	if len(roots) == 0 {
		return nil, nil
	}
	procs, err := proc.Table()
	if err != nil {
		return nil, err
	}
	table := map[int]proc.Entry{}
	for _, p := range procs {
		table[p.Pid] = p
	}
	terms := owned(table, roots)
	found := list(listeners(slices.Collect(maps.Keys(terms))), table, terms)
	// One that can't be described has exited since it was listed.
	out := found[:0]
	for _, p := range found {
		read, err := proc.Read(p.Pid)
		cwd, started, ok := describe(p.Pid)
		if err == nil && ok {
			p.Argv, p.Cwd, p.StartedAt = read.Argv, cwd, started
			out = append(out, p)
		}
	}
	return out, nil
}

// owned maps every process under a Terminal's root, the root included, to that Terminal.
func owned(table map[int]proc.Entry, roots map[int]string) map[int]string {
	out := map[int]string{}
	for pid := range table {
		// Bounded, as a table read while pids are reused could hold a loop.
		for p, n := pid, 0; p > 1 && n < len(table); p, n = table[p].Ppid, n+1 {
			if id, ok := roots[p]; ok {
				out[pid] = id
				break
			}
		}
	}
	return out
}

// list is one Port for each port a process holds, in port order. A socket a fork inherited is left to its parent,
// and a port held on several addresses shows once, as one localhost reaches if any does, IPv4 before IPv6.
func list(ls []listener, table map[int]proc.Entry, terms map[int]string) []proto.Port {
	slices.SortFunc(ls, func(a, b listener) int {
		return cmp.Or(cmp.Compare(a.port, b.port), cmp.Compare(a.pid, b.pid), cmp.Compare(remote(a.addr), remote(b.addr)), a.addr.Compare(b.addr))
	})
	held := map[listener]bool{}
	for _, l := range ls {
		held[l] = true
	}
	var out []proto.Port
	for _, l := range ls {
		if held[listener{table[l.pid].Ppid, l.port, l.addr}] {
			continue
		}
		if n := len(out); n > 0 && out[n-1].Port == l.port && out[n-1].Pid == l.pid {
			continue
		}
		out = append(out, proto.Port{Pid: l.pid, Pgid: table[l.pid].Pgrp, Port: l.port, Address: l.addr.String(), TerminalID: terms[l.pid]})
	}
	return out
}

// remote is 1 for an address localhost doesn't reach, else 0.
func remote(a netip.Addr) int {
	if a = a.Unmap(); a.IsLoopback() || a.IsUnspecified() {
		return 0
	}
	return 1
}
