// Package proc reads the processes behind a PTY from the kernel.
package proc

// Entry is one process in the table.
type Entry struct {
	Pid, Ppid, Pgrp int
	Zombie          bool // set on Linux only
	OrphanSid       int  // session of a live process of this user adopted by init or systemd, else zero
}

type Proc struct {
	Pid  int
	Sid  int // set by Orphans only
	Argv []string
	Env  []string
	// Partial is set on Linux when a live process shows no command line at all, as for the moment of an exec: Argv is
	// only the kernel's name, and a read a moment later has the rest. A process that is ending, or stuck, can show none
	// for longer, so a reader that waits for the rest bounds the wait.
	Partial bool
}
