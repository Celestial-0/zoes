//go:build !linux

package proc

// ReadArgv is Read: off Linux the kernel answers the command line and the environment at once.
func ReadArgv(pid int) (Proc, error) { return Read(pid) }

// WithEnv is p, whose environment ReadArgv already read.
func WithEnv(p Proc) Proc { return p }
