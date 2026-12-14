package hostop

import (
	"os"
	"os/exec"

	"golang.org/x/sys/windows"
)

// tree is a Job Object rather than taskkill /T, which can't reach a child whose parent already exited.
type tree struct{ job windows.Handle }

func newTree(cmd *exec.Cmd) (*tree, error) {
	job, err := windows.CreateJobObject(nil, nil)
	if err != nil {
		return nil, err
	}
	cmd.Cancel = func() error {
		windows.TerminateJobObject(job, 1)
		return cmd.Process.Kill()
	}
	return &tree{job}, nil
}

// adopt puts p in the job. A child p starts before this lands stays outside it; if it fails, Cancel still kills p.
func (t *tree) adopt(p *os.Process) {
	h, err := windows.OpenProcess(windows.PROCESS_SET_QUOTA|windows.PROCESS_TERMINATE, false, uint32(p.Pid))
	if err != nil {
		return
	}
	defer windows.CloseHandle(h)
	windows.AssignProcessToJobObject(t.job, h)
}

func (t *tree) close() { windows.CloseHandle(t.job) }
