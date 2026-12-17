package proc

import "golang.org/x/sys/unix"

// Started is when pid started, in unix milliseconds. With the pid it names one process: a reused pid starts later.
func Started(pid int) (int64, error) {
	kp, err := unix.SysctlKinfoProc("kern.proc.pid", pid)
	if err != nil {
		return 0, err
	}
	t := kp.Proc.P_starttime
	return int64(t.Sec)*1000 + int64(t.Usec)/1000, nil
}
