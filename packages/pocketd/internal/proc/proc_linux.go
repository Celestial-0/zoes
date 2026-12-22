package proc

import (
	"bytes"
	"errors"
	"os"
	"slices"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
)

// stat is the part of /proc/<pid>/stat this package uses.
type stat struct {
	comm                string
	state               byte
	ppid, pgrp, session int
	thread              bool // a thread's own, not its process's
}

// readStat parses /proc/<pid>/stat. comm sits in parentheses and may itself
// hold spaces and parentheses, so the fields after it start at the last ')'.
func readStat(pid int) (stat, error) {
	var buf [1024]byte
	b, err := slurp("/proc/"+strconv.Itoa(pid)+"/stat", buf[:0])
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
	s := stat{comm: string(b[open+1 : end])}
	n := 0
	for f := range bytes.FieldsSeq(b[end+1:]) {
		var err error
		switch n {
		case 0:
			if len(f) != 1 {
				return stat{}, errors.New("proc: malformed stat")
			}
			s.state = f[0]
		case 1:
			s.ppid, err = strconv.Atoi(string(f))
		case 2:
			s.pgrp, err = strconv.Atoi(string(f))
		case 3:
			s.session, err = strconv.Atoi(string(f))
		case exitSignal:
			s.thread = string(f) == "-1"
		}
		if err != nil {
			return stat{}, err
		}
		if n++; n > exitSignal {
			break
		}
	}
	if n < 4 {
		return stat{}, errors.New("proc: malformed stat")
	}
	return s, nil
}

// exitSignal is where, counting from the state, stat has the signal a task's end sends its parent: -1 for a thread that
// isn't its process's first, and for nothing else.
const exitSignal = 35

// slurp appends what the file at path holds to buf. A file of /proc is read with the three calls it takes, where
// os.ReadFile also asks its size and offers it to the poller.
func slurp(path string, buf []byte) ([]byte, error) {
	fd, err := retried(func() (int, error) { return syscall.Open(path, syscall.O_RDONLY|syscall.O_CLOEXEC, 0) })
	if err != nil {
		return nil, err
	}
	defer syscall.Close(fd)
	for {
		if len(buf) == cap(buf) {
			buf = slices.Grow(buf, max(512, cap(buf)))
		}
		n, err := retried(func() (int, error) { return syscall.Read(fd, buf[len(buf):cap(buf)]) })
		if err != nil {
			return nil, err
		}
		if n <= 0 {
			return buf, nil
		}
		buf = buf[:len(buf)+n]
	}
}

func retried(call func() (int, error)) (int, error) {
	for {
		if n, err := call(); err != syscall.EINTR {
			return n, err
		}
	}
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
	read    time.Time // when the read it went by was made, by the clock

	root   int         // whose tree is held
	tree   map[int]int // root and the processes under it, each with how many looks in a row haven't shown it there
	at     int         // how far in the newcomers the last look got
	walked time.Time   // when the tree was last found among every process
	found  time.Time   // walked by the clock, as now may be a test's
}

// Members lists group pgid's live processes, in pid order, at now.
func (g *Group) Members(pgid, root int, now time.Time) ([]int, error) {
	g.mu.Lock()
	defer g.mu.Unlock()
	began := time.Now()
	under, err := g.under(pgid, root, now)
	if err == nil && !g.mayBeOutside(pgid, under, now) {
		g.pgid, g.members = pgid, under
		return under, nil
	}
	all, read, err := g.everywhere(pgid, under, now, began)
	if err != nil {
		return nil, err
	}
	g.read = read
	// The read may be another Group's, from a while ago: the next is due a rescan after it was made.
	g.looked, g.pgid, g.members, g.scanned = true, pgid, all, now.Add(-time.Since(read))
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

// under lists group pgid's live processes among root and the processes under it, in pid order. It fails when root is
// gone. It finds the tree among every process at its first look, every GroupRescan, and when what started since the last
// look isn't known; else it reads only the processes it held and the new ones. On a kernel that doesn't tell what
// started, it walks the tree at each look.
func (g *Group) under(pgid, root int, now time.Time) ([]int, error) {
	started, at, known := born.look(g.at)
	if at < 0 {
		g.tree = nil
		return walk(pgid, root)
	}
	if !known || root != g.root {
		g.tree = nil
	}
	if g.tree == nil || now.Sub(g.walked) >= GroupRescan {
		held, from, err := treeOf(root, g.found)
		if err != nil {
			return nil, err
		}
		if started, at, known = born.look(from); !known {
			// Too much starts to follow.
			g.tree = nil
			return walk(pgid, root)
		}
		if g.tree == nil {
			g.tree = map[int]int{}
		}
		for _, pid := range held {
			g.tree[pid] = 0
		}
		g.root, g.walked, g.found = root, now, time.Now()
	}
	g.at = at
	for grew := true; grew; {
		grew = false
		for _, p := range started {
			_, under := g.tree[p.ppid]
			if _, held := g.tree[p.pid]; under && !held {
				g.tree[p.pid], grew = 0, true
			}
		}
	}
	stats := make(map[int]stat, len(g.tree))
	for pid := range g.tree {
		if s, err := readStat(pid); err == nil {
			stats[pid] = s
		}
	}
	if _, ok := stats[root]; !ok {
		g.tree = nil
		return nil, syscall.ESRCH
	}
	var out []int
	for pid := range g.tree {
		if !reaches(pid, root, stats) {
			// Gone, or left to init: nothing comes back under root. Not at once, as one read may fail.
			if g.tree[pid]++; g.tree[pid] > 1 {
				delete(g.tree, pid)
			}
			continue
		}
		g.tree[pid] = 0
		if s := stats[pid]; s.pgrp == pgid && s.state != 'Z' {
			out = append(out, pid)
		}
	}
	slices.Sort(out)
	return out, nil
}

// reaches reports whether pid is root or under it, by each one's parent in stats.
func reaches(pid, root int, stats map[int]stat) bool {
	for range len(stats) + 1 {
		s, ok := stats[pid]
		if !ok || pid == root {
			return ok
		}
		pid = s.ppid
	}
	return false
}

// walk is under by a walk of root's tree, which reads a file for each thread in it.
func walk(pgid, root int) ([]int, error) {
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

// table is every process as last read, which the Groups share: each needs it once every GroupRescan, so one read then
// does for all of them.
var table struct {
	mu    sync.Mutex
	read  time.Time
	at    int // how far in the newcomers the read began
	procs map[int]stat
}

// readTable reads every process, or keeps the last read when it is from after since; a zero since always reads.
// table.mu is held.
func readTable(since time.Time) error {
	if !since.IsZero() && table.read.After(since) && time.Since(table.read) < GroupRescan {
		return nil
	}
	read := time.Now()
	_, at, _ := born.look(-1)
	all, err := pids()
	if err != nil {
		return err
	}
	procs := make(map[int]stat, len(all))
	for _, pid := range all {
		if s, err := readStat(pid); err == nil {
			procs[pid] = s
		}
	}
	table.read, table.at, table.procs = read, at, procs
	return nil
}

// treeOf is root and every process under it when every process was last read, after since, and how far in the newcomers
// that was.
func treeOf(root int, since time.Time) (tree []int, at int, err error) {
	table.mu.Lock()
	defer table.mu.Unlock()
	if err := readTable(since); err != nil {
		return nil, 0, err
	}
	for pid := range table.procs {
		if reaches(pid, root, table.procs) {
			tree = append(tree, pid)
		}
	}
	return tree, table.at, nil
}

// everywhere lists group pgid's live processes wherever they are, in pid order, and when every process was read for it.
// A look that is only due for its rescan may take a read made for another Group since its own; any other takes only
// one made since it began, as finding its tree makes.
func (g *Group) everywhere(pgid int, under []int, now, began time.Time) ([]int, time.Time, error) {
	since := began
	if g.looked && pgid == g.pgid && !g.outside && len(under) > 0 && now.Sub(g.scanned) >= GroupRescan {
		since = g.read
	}
	table.mu.Lock()
	defer table.mu.Unlock()
	was := table.read
	if err := readTable(since); err != nil {
		return nil, time.Time{}, err
	}
	var out []int
	for pid, s := range table.procs {
		if s.pgrp == pgid && s.state != 'Z' {
			out = append(out, pid)
		}
	}
	if table.read.Equal(was) {
		// Read a while ago: what is left of it, and what the look itself found.
		out = slices.DeleteFunc(append(out, g.members...), func(pid int) bool {
			s, err := readStat(pid)
			return err != nil || s.pgrp != pgid || s.state == 'Z'
		})
		out = append(out, under...)
	}
	slices.Sort(out)
	return slices.Compact(out), table.read, nil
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
	p, err := ReadArgv(pid)
	return WithEnv(p), err
}

// ReadArgv is Read without the environment, for a look that only asks what runs; WithEnv fills it in.
func ReadArgv(pid int) (Proc, error) {
	var buf [4096]byte
	b, err := slurp("/proc/"+strconv.Itoa(pid)+"/cmdline", buf[:0])
	if argv := split(b); err == nil && len(argv) > 0 && argv[0] != "" {
		return Proc{Pid: pid, Argv: argv}, nil
	}
	s, serr := readStat(pid)
	if serr != nil {
		return Proc{}, serr
	}
	// An Env that is empty, not nil: WithEnv has none to read.
	return Proc{Pid: pid, Argv: []string{s.comm}, Env: []string{}, Partial: err == nil && len(b) == 0 && s.state != 'Z'}, nil
}

// WithEnv is p, as ReadArgv read it, with its environment. One read by the kernel's name has none.
func WithEnv(p Proc) Proc {
	if p.Env == nil && p.Pid > 0 {
		env, _ := os.ReadFile("/proc/" + strconv.Itoa(p.Pid) + "/environ")
		p.Env = split(env)
	}
	return p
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
