// Package sysstat reads this machine's CPU, memory, disk, network and process
// counters. Everything is cumulative or instantaneous; rates are the caller's.
package sysstat

import (
	"strings"
	"unicode/utf8"
)

// Stats is the ops `stats` reply (cap stats.v1).
type Stats struct {
	// T is when it was read, in Unix milliseconds.
	T int64 `json:"t"`
	// Boot is when the machine booted, in Unix seconds.
	Boot    int64      `json:"boot"`
	Machine string     `json:"machine"`
	System  string     `json:"system"`
	Cores   int        `json:"cores"`
	CPU     CPU        `json:"cpu"`
	Load    [3]float64 `json:"load"`
	Mem     Mem        `json:"mem"`
	Disk    Disk       `json:"disk"`
	Net     Net        `json:"net"`
	// Arch is GOARCH; "" from an older pocketd.
	Arch string `json:"arch,omitempty"`
	// GPU and Battery are macOS only; each is nil when the machine has none or
	// does not say.
	GPU     *GPU     `json:"gpu,omitempty"`
	Battery *Battery `json:"battery,omitempty"`
	Procs   []Proc   `json:"procs,omitempty"`
}

// CPU counts ticks over all cores since boot. User and System split Busy
// (User counts nice time, System counts interrupt time on Linux) and are 0,
// so omitted, when the OS does not say.
type CPU struct {
	Busy   uint64 `json:"busy"`
	Total  uint64 `json:"total"`
	User   uint64 `json:"user,omitempty"`
	System uint64 `json:"system,omitempty"`
}

// GPU is the first accelerator that reports statistics. Util is a percentage
// and Mem the system memory it holds, in bytes.
type GPU struct {
	Name string `json:"name"`
	Util int    `json:"util"`
	Mem  uint64 `json:"mem"`
}

// Battery is the internal battery. Minutes is the time to empty or to full and
// is omitted while the OS is still working it out. PowerMw is the whole
// system's draw in milliwatts and Health the percentage of design capacity the
// cell still holds.
type Battery struct {
	Pct      int  `json:"pct"`
	External bool `json:"external"`
	Charging bool `json:"charging"`
	Minutes  int  `json:"minutes,omitempty"`
	PowerMw  int  `json:"powerMw,omitempty"`
	Health   int  `json:"health,omitempty"`
}

type Mem struct {
	Total     uint64 `json:"total"`
	Parts     []Part `json:"parts"`
	SwapUsed  uint64 `json:"swapUsed"`
	SwapTotal uint64 `json:"swapTotal"`
	// Pressure is "normal", "elevated" or "high", and "" when the OS does not say.
	Pressure string `json:"pressure,omitempty"`
}

// Part is one slice of memory. A Cache part is reclaimable, so not in use.
type Part struct {
	Name  string `json:"name"`
	Bytes uint64 `json:"bytes"`
	Cache bool   `json:"cache,omitempty"`
}

type Disk struct {
	Read    uint64   `json:"read"`
	Written uint64   `json:"written"`
	Volumes []Volume `json:"volumes"`
}

type Volume struct {
	Name  string `json:"name"`
	Mount string `json:"mount"`
	Used  uint64 `json:"used"`
	Total uint64 `json:"total"`
}

type Net struct {
	// Iface is the primary interface; Rx and Tx are its bytes alone, as the
	// others (a VPN, a bridge) would count the same traffic twice.
	Iface   string `json:"iface"`
	Rx      uint64 `json:"rx"`
	Tx      uint64 `json:"tx"`
	Tailnet string `json:"tailnet,omitempty"`
}

// Proc's Start, in Unix milliseconds, tells a reused pid from the same process.
type Proc struct {
	Pid   int    `json:"pid"`
	Ppid  int    `json:"ppid"`
	User  string `json:"user"`
	Name  string `json:"name"`
	Cmd   string `json:"cmd"`
	CPUMs uint64 `json:"cpuMs"`
	RSS   uint64 `json:"rss"`
	Start int64  `json:"start"`
	// EnergyNj is cumulative energy in nanojoules, macOS only; 0, so omitted,
	// when the OS denies it.
	EnergyNj uint64 `json:"energyNj,omitempty"`
	// Footprint is the memory Activity Monitor charges the process, which,
	// unlike RSS, leaves out pages it shares; macOS only, omitted when denied.
	Footprint uint64 `json:"footprint,omitempty"`
	// App is the .app bundle the executable runs from, macOS only.
	App string `json:"app,omitempty"`
	// Restricted is set when the OS denied the CPU and memory counters.
	Restricted bool `json:"restricted,omitempty"`
}

const maxCmd = 200

// bundle names the outermost .app bundle an executable path runs from, as
// Activity Monitor groups a browser's helpers under the browser; "" outside one.
func bundle(exe string) string {
	end := strings.Index(exe, ".app/Contents/")
	if !strings.HasPrefix(exe, "/") || end < 0 {
		return ""
	}
	return exe[strings.LastIndexByte(exe[:end], '/')+1 : end]
}

// capCmd cuts a command line to maxCmd bytes without splitting a UTF-8 character.
func capCmd(s string) string {
	if len(s) <= maxCmd {
		return s
	}
	n := maxCmd
	for n > 0 && !utf8.RuneStart(s[n]) {
		n--
	}
	return s[:n]
}
