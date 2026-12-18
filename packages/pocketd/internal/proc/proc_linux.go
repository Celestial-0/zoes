package proc

import (
	"bytes"
	"errors"
	"os"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"
)

// stat is the part of /proc/<pid>/stat this package uses.
type stat struct {
	comm                string
	state               byte
	ppid, pgrp, session int
}

// readStat parses /proc/<pid>/stat. comm sits in parentheses and may itself
// hold spaces and parentheses, so the fields after it start at the last ')'.
func readStat(pid int) (stat, error) {
	b, err := os.ReadFile("/proc/" + strconv.Itoa(pid) + "/stat")
	if err != nil {
		return stat{}, err
	}
	return parseStat(b)
}

func parseStat(b []byte) (stat, error) {
	open, end := bytes.IndexByte(b, '('), bytes.LastIndexByte(b, ')')
	if open < 0 || end < open {
		return stat{}, errors.New("proc: malformed stat")
	}
	f := strings.Fields(string(b[end+1:]))
	if len(f) < 4 || len(f[0]) != 1 {
		return stat{}, errors.New("proc: malformed stat")
	}
	var s stat
	s.comm, s.state = string(b[open+1:end]), f[0][0]
	var err error
	if s.ppid, err = strconv.Atoi(f[1]); err != nil {
		return stat{}, err
	}
	if s.pgrp, err = strconv.Atoi(f[2]); err != nil {
		return stat{}, err
	}
	if s.session, err = strconv.Atoi(f[3]); err != nil {
		return stat{}, err
	}
	return s, nil
}

// pids lists every process /proc shows.
func pids() ([]int, error) {
	ents, err := os.ReadDir("/proc")
	if err != nil {
		return nil, err
	}
	var ps []int
	for _, e := range ents {
		if pid, err := strconv.Atoi(e.Name()); err == nil {
			ps = append(ps, pid)
		}
	}
	return ps, nil
}

// Table lists every process.
func Table() ([]Entry, error) {
	all, err := pids()
	if err != nil {
		return nil, err
	}
	adopters := map[int]bool{1: true}
	var out []Entry
	for _, pid := range all {
		if s, err := readStat(pid); err == nil {
			if s.comm == "systemd" {
				adopters[pid] = true
			}
			out = append(out, Entry{Pid: pid, Ppid: s.ppid, Pgrp: s.pgrp, Zombie: s.state == 'Z', OrphanSid: s.session})
		}
	}
	uid := os.Getuid()
	for i, p := range out {
		if !adopters[p.Ppid] || p.Zombie || ruid(p.Pid) != uid {
			out[i].OrphanSid = 0
		}
	}
	return out, nil
}

func Members(pgid int) ([]int, error) {
	all, err := pids()
	if err != nil {
		return nil, err
	}
	var out []int
	for _, pid := range all {
		if s, err := readStat(pid); err == nil && s.pgrp == pgid && s.state != 'Z' {
			out = append(out, pid)
		}
	}
	slices.Sort(out)
	return out, nil
}

// GroupRescan is how often a Group reads every process however its group looks, so a member no look saw leave root's
// tree, left to init by a parent that came and went between two looks, is found.
var GroupRescan = 5 * time.Second

// Group finds a terminal's foreground group from root, the terminal's own process, and the processes under it: a few
// reads of /proc, where Members reads every process on the machine. A process whose parent exits is left to init, or
// to a subreaper, outside root's tree though still in the group, so a Group reads every process as well when one may
// have been: at its first look, at a new group, when a member it saw last is still in the group but no longer under
// root, while some of the group are outside it, and every GroupRescan.
type Group struct {
	mu      sync.Mutex
	looked  bool
	pgid    int
	members []int     // what the last look found
	outside bool      // the last look found some of the group outside root's tree
	scanned time.Time // when the last look that read every process ran
}

// Members lists group pgid's live processes, in pid order, at now.
func (g *Group) Members(pgid, root int, now time.Time) ([]int, error) {
	g.mu.Lock()
	defer g.mu.Unlock()
	under, err := groupUnder(pgid, root)
	if err == nil && !g.mayBeOutside(pgid, under, now) {
		g.pgid, g.members = pgid, under
		return under, nil
	}
	all, err := Members(pgid)
	if err != nil {
		return nil, err
	}
	g.looked, g.pgid, g.members, g.scanned = true, pgid, all, now
	g.outside = slices.ContainsFunc(all, func(pid int) bool { return !slices.Contains(under, pid) })
	return all, nil
}

// mayBeOutside reports whether some of group pgid may be outside root's tree, where under, its members inside, doesn't
// show them.
func (g *Group) mayBeOutside(pgid int, under []int, now time.Time) bool {
	if !g.looked || pgid != g.pgid || g.outside || len(under) == 0 {
		return true
	}
	if now.Sub(g.scanned) >= GroupRescan {
		return true
	}
	return slices.ContainsFunc(g.members, func(pid int) bool {
		if slices.Contains(under, pid) {
			return false
		}
		s, err := readStat(pid)
		return err == nil && s.pgrp == pgid && s.state != 'Z'
	})
}

// groupUnder lists group pgid's live processes among root and the processes under it, in pid order. It fails when
// root's children can't be read.
func groupUnder(pgid, root int) ([]int, error) {
	tree, err := descendants(root)
	if err != nil {
		return nil, err
	}
	var out []int
	for _, pid := range tree {
		if s, err := readStat(pid); err == nil && s.pgrp == pgid && s.state != 'Z' {
			out = append(out, pid)
		}
	}
	slices.Sort(out)
	return out, nil
}

// descendants is root and every process under it. It fails only when root's own children can't be read: root gone, or
// a kernel built without them.
func descendants(root int) ([]int, error) {
	kids, err := children(root)
	if err != nil {
		return nil, err
	}
	out := append([]int{root}, kids...)
	for i := 1; i < len(out); i++ {
		kids, _ := children(out[i]) // whatever it could read: one gone since its parent listed it has none
		out = append(out, kids...)
	}
	return out, nil
}

// children lists the processes pid started, from each of its threads' children file. err is the first that couldn't
// be read; the others' children are still listed.
func children(pid int) (kids []int, err error) {
	dir := "/proc/" + strconv.Itoa(pid) + "/task/"
	tasks, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	for _, task := range tasks {
		b, rerr := os.ReadFile(dir + task.Name() + "/children")
		if rerr != nil {
			if err == nil {
				err = rerr
			}
			continue
		}
		for _, f := range strings.Fields(string(b)) {
			if pid, err := strconv.Atoi(f); err == nil {
				kids = append(kids, pid)
			}
		}
	}
	return kids, err
}

// Read falls back to the kernel's name when argv is unreadable or blank: a
// zombie, a kernel thread, a process run with an empty argv[0], or one in the
// middle of an exec. That last is Partial: while exec sets up the new argv the
// kernel shows no command line at all, though it shows the new name already.
// A blank argv still reads as its NULs, so it never is.
// environ is readable only for the same user.
func Read(pid int) (Proc, error) {
	dir := "/proc/" + strconv.Itoa(pid) + "/"
	b, err := os.ReadFile(dir + "cmdline")
	if argv := split(b); err == nil && len(argv) > 0 && argv[0] != "" {
		env, _ := os.ReadFile(dir + "environ")
		return Proc{Pid: pid, Argv: argv, Env: split(env)}, nil
	}
	s, serr := readStat(pid)
	if serr != nil {
		return Proc{}, serr
	}
	return Proc{Pid: pid, Argv: []string{s.comm}, Partial: err == nil && len(b) == 0 && s.state != 'Z'}, nil
}

func Parent(pid int) (int, error) {
	s, err := readStat(pid)
	if err != nil {
		return 0, err
	}
	return s.ppid, nil
}

// split reads NUL-terminated strings. A process that rewrote its title in
// place leaves NUL fill, so trailing empty strings are dropped.
func split(b []byte) []string {
	b = bytes.TrimRight(b, "\x00")
	if len(b) == 0 {
		return nil
	}
	var out []string
	for s := range bytes.SplitSeq(b, []byte{0}) {
		out = append(out, string(s))
	}
	return out
}

// Mine is whether pid runs as this user.
func Mine(pid int) bool { return ruid(pid) == os.Getuid() }
