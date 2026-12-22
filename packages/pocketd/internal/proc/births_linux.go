package proc

import (
	"bytes"
	"strconv"
	"sync"
	"time"
)

const (
	// birthsMax is how many pids one look reads one by one; past it, reading each terminal's own tree costs less.
	birthsMax = 1024
	// birthsStarting is how many of the last pids may still be starting when a read of every process begins.
	birthsStarting = 128
	// birthsKept is how many newcomers are kept for the Groups that haven't looked since.
	birthsKept = 4096
	// bornWithin is how long a pid the kernel gave out may take to show in /proc before it is taken for gone.
	bornWithin = 100 * time.Millisecond
)

// newborn is a process that started since the last look, and its parent when it was read.
type newborn struct{ pid, ppid int }

// unborn is a pid /proc doesn't show yet: when it was first looked for, and how far the list then was.
type unborn struct {
	since time.Time
	at    int
}

// births lists the processes started on the machine, once for every Group. A process gets into a tree only by being
// started in it, and the kernel gives out pids in order and tells the last one, so the pids since the last look are the
// only ones that can be new to a tree: a few reads, where walking a tree reads a file for each thread in it.
type births struct {
	mu    sync.Mutex
	ready bool
	last  int // the last pid given out at the last look
	first int // position in the whole list of log[0]
	log   []newborn
	// unborn are pids given out that /proc didn't show yet: still being started, or gone already.
	unborn map[int]unborn
}

var born births

// look reads what started since the last look. since is what started from position from on, and at the position past the
// newest; known is false when that isn't told, so only finding the tree again tells. at is -1 on a kernel that never does.
func (b *births) look(from int) (since []newborn, at int, known bool) {
	b.mu.Lock()
	defer b.mu.Unlock()
	last, err := lastPid()
	if err != nil {
		b.reset(0)
		b.ready = false
		return nil, -1, false
	}
	if !b.ready || last < b.last || last-b.last > birthsMax {
		b.reset(last)
		// Read below, so one still being started isn't missed by the read of every process this sends the Groups to.
		b.last = max(0, last-birthsStarting)
		from = -1
	}
	at = b.first + len(b.log)
	now := time.Now()
	for pid, u := range b.unborn {
		had := b.first + len(b.log)
		if b.read(pid) {
			delete(b.unborn, pid)
			// What it started may have been listed before it, and passed over then as under no tree: list it again.
			if b.first+len(b.log) > had && u.at >= b.first {
				b.log = append(b.log, b.log[u.at-b.first:had-b.first]...)
			} else if u.at < b.first {
				b.reset(b.last)
				from = -1
				break
			}
			continue
		}
		if now.Sub(u.since) >= bornWithin {
			delete(b.unborn, pid)
		}
	}
	for pid := b.last + 1; pid <= last; pid++ {
		if _, waited := b.unborn[pid]; !waited && !b.read(pid) {
			b.unborn[pid] = unborn{now, b.first + len(b.log)}
		}
	}
	b.last = last
	if from < b.first {
		return nil, at, false
	}
	at = b.first + len(b.log)
	return b.log[from-b.first:], at, true
}

// reset forgets every newcomer, so each Group reads its tree again. It still waits for the unborn.
func (b *births) reset(last int) {
	b.first += len(b.log) + 1
	b.log, b.last, b.ready = nil, last, true
	if b.unborn == nil {
		b.unborn = map[int]unborn{}
	}
	for pid, u := range b.unborn {
		b.unborn[pid] = unborn{u.since, b.first}
	}
}

// read notes process pid; false when /proc doesn't show it.
func (b *births) read(pid int) bool {
	s, err := readStat(pid)
	if err != nil {
		return false
	}
	if s.thread {
		return true
	}
	if len(b.log) >= birthsKept {
		// A copy, as Groups may still read the old one.
		drop := birthsKept / 2
		b.log = append(make([]newborn, 0, birthsKept), b.log[drop:]...)
		b.first += drop
	}
	b.log = append(b.log, newborn{pid, s.ppid})
	return true
}

var lastPidFile = "/proc/sys/kernel/ns_last_pid"

// lastPid is the last pid the kernel gave out in this pid namespace, to a process or a thread. It isn't read from
// /proc/loadavg, which a container's lxcfs makes up. A kernel built without it fails, and Groups walk their trees.
func lastPid() (int, error) {
	var buf [32]byte
	b, err := slurp(lastPidFile, buf[:0])
	if err != nil {
		return 0, err
	}
	return strconv.Atoi(string(bytes.TrimSpace(b)))
}
