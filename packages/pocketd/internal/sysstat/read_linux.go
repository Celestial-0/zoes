//go:build linux

package sysstat

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"time"

	"golang.org/x/sys/unix"
)

// Read reports this machine. A process that exits mid-read is left out.
func Read(procs bool) (Stats, error) {
	st := Stats{T: time.Now().UnixMilli(), Cores: runtime.NumCPU(), Arch: runtime.GOARCH}

	b, err := os.ReadFile("/proc/stat")
	if err != nil {
		return st, err
	}
	if st.CPU, err = parseStat(b); err != nil {
		return st, err
	}
	st.Boot, _ = parseBtime(b)
	if b, err = os.ReadFile("/proc/loadavg"); err != nil {
		return st, err
	}
	if st.Load, err = parseLoadavg(b); err != nil {
		return st, err
	}

	if b, err = os.ReadFile("/proc/meminfo"); err != nil {
		return st, err
	}
	info := parseMeminfo(b)
	if st.Mem, err = memFromInfo(info); err != nil {
		return st, err
	}
	psi, _ := os.ReadFile("/proc/pressure/memory")
	st.Mem.Pressure = pressureOf(psi)

	st.Disk = readDisk()
	if b, err = os.ReadFile("/proc/net/dev"); err == nil {
		route, _ := os.ReadFile("/proc/net/route")
		st.Net.Iface, st.Net.Rx, st.Net.Tx = parseNetDev(b, parseDefaultRoute(route))
	}

	b, _ = os.ReadFile("/proc/cpuinfo")
	if st.Machine = parseCPUModel(b); st.Machine == "" {
		st.Machine = runtime.GOARCH
	}
	b, _ = os.ReadFile("/etc/os-release")
	if st.System = parsePrettyName(b); st.System == "" {
		st.System = "Linux"
	}

	if procs {
		st.Procs = readProcs(st.Boot)
	}
	return st, nil
}

func readDisk() Disk {
	var d Disk
	if b, err := os.ReadFile("/proc/diskstats"); err == nil {
		d.Read, d.Written = parseDiskstats(b, func(name string) bool {
			_, err := os.Stat(filepath.Join("/sys/block", name))
			return err == nil
		})
	}
	d.Volumes = []Volume{}
	b, err := os.ReadFile("/proc/self/mounts")
	if err != nil {
		return d
	}
	for _, m := range parseMounts(b) {
		var sfs unix.Statfs_t
		if unix.Statfs(m.point, &sfs) != nil || sfs.Blocks == 0 {
			continue
		}
		bs := uint64(sfs.Bsize)
		d.Volumes = append(d.Volumes, Volume{Name: volumeName(m.point), Mount: m.point, Used: (sfs.Blocks - sfs.Bfree) * bs, Total: sfs.Blocks * bs})
	}
	return d
}

func readProcs(boot int64) []Proc {
	ents, err := os.ReadDir("/proc")
	if err != nil {
		return nil
	}
	page := uint64(os.Getpagesize())
	var out []Proc
	for _, e := range ents {
		pid, err := strconv.Atoi(e.Name())
		if err != nil {
			continue
		}
		if p, ok := readProc(pid, page, boot); ok {
			out = append(out, p)
		}
	}
	return out
}

// readProc is false for a process that vanished. One whose status or memory
// files are denied (hidepid) is listed as restricted, with the owner of its
// /proc directory as its user.
func readProc(pid int, page uint64, boot int64) (Proc, bool) {
	dir := "/proc/" + strconv.Itoa(pid) + "/"
	b, err := os.ReadFile(dir + "stat")
	if err != nil {
		return Proc{}, false
	}
	ps, err := parseProcStat(b)
	if err != nil {
		return Proc{}, false
	}
	p := Proc{Pid: pid, Ppid: ps.ppid, Name: ps.name}
	if boot > 0 {
		p.Start = boot*1000 + int64(ticksToMs(ps.start))
	}
	b, _ = os.ReadFile(dir + "cmdline")
	p.Cmd = capCmd(parseCmdline(b, ps.name))

	status, err1 := os.ReadFile(dir + "status")
	statm, err2 := os.ReadFile(dir + "statm")
	if errors.Is(err1, fs.ErrNotExist) || errors.Is(err2, fs.ErrNotExist) {
		return Proc{}, false
	}
	uid, uidErr := parseStatusUID(status)
	pages, pagesErr := parseStatmPages(statm)
	if err1 != nil || err2 != nil || uidErr != nil || pagesErr != nil {
		var st unix.Stat_t
		if unix.Stat(dir, &st) == nil {
			p.User = userName(st.Uid)
		}
		p.Restricted = true
		return p, true
	}
	p.User, p.CPUMs, p.RSS = userName(uid), ticksToMs(ps.ticks), pages*page
	return p, true
}
