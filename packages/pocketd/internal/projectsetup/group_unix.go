//go:build unix

package projectsetup

import (
	"os/exec"
	"syscall"
)

// ownGroup puts git and what it starts (ssh, index-pack) in a group of their own, which stopping kills whole: a
// clone that outlived its folder's removal would write it again.
func ownGroup(cmd *exec.Cmd) {
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error { return syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL) }
}
