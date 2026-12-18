// Package ports finds the TCP ports the processes under pocketd's Terminals, or of its user, listen on.
package ports

import (
	"cmp"
	"maps"
	"net/netip"
	"os"
	"slices"
	"strconv"

	"pocketd/internal/envdir"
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
	return scan(roots, true)
}

// Listing may use inherited hints. Stop requires kernel ancestry or
// membership in a session whose leader belongs to a live Terminal.
func scan(roots map[int]string, hints bool) ([]proto.Port, error) {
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
	terms := owned(table, withOrphans(table, roots, hints))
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

func mine() ([]proto.Port, error) {
	procs, err := proc.Table()
	if err != nil {
		return nil, err
	}
	table := map[int]proc.Entry{}
	var pids []int
	for _, p := range procs {
		table[p.Pid] = p
		// pocketd's own listeners (MCP, previews, sign-in callbacks) stay out of reach.
		if !p.Zombie && p.Pid != os.Getpid() {
			pids = append(pids, p.Pid)
		}
	}
	ls := slices.DeleteFunc(listeners(pids), func(l listener) bool { return !proc.Mine(l.pid) })
	return list(ls, table, nil), nil
}

// An agent's shell may exit before its server. An adopted process of this
// user still belongs to its Terminal's session, or, after setsid, carries
// both the Terminal ID and the pid of the holder that started its root.
func withOrphans(table map[int]proc.Entry, roots map[int]string, hints bool) map[int]string {
	holders := map[string]int{}
	for pid, id := range roots {
		if root := table[pid]; root.Ppid > 1 && !root.Zombie {
			holders[id] = root.Ppid
		}
	}
	out := maps.Clone(roots)
	leaders := owned(table, roots)
	for _, p := range table {
		if p.OrphanSid == 0 {
			continue
		}
		if id, ok := leaders[p.OrphanSid]; ok && holders[id] != 0 {
			out[p.Pid] = id
			continue
		}
		if !hints {
			continue
		}
		// A detached session's leader can outlive the shell that launched
		// this listener. Check both inherited markers even in that case.
		read, err := proc.Read(p.Pid)
		if err != nil {
			continue
		}
		id := envdir.Value(read.Env, "POCKETD_PTY")
		if parent, ok := holders[id]; ok && envdir.Value(read.Env, proc.Marker) == strconv.Itoa(parent) {
			out[p.Pid] = id
		}
	}
	return out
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
