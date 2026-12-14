//go:build unix

package hostop

import (
	"os"
	"os/exec"
	"syscall"
)

type tree struct{}

func newTree(cmd *exec.Cmd) (*tree, error) {
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error { return syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL) }
	return &tree{}, nil
}

func (*tree) adopt(*os.Process) {}

func (*tree) close() {}
