//go:build unix

package voice

import (
	"os"
	"os/exec"
	"time"

	"github.com/creack/pty"

	"pocketd/internal/proc"
)

const grabScriptName = "grab.sh"

const grabScript = `#!/bin/sh
cat "$1" > "$ZOES_VOICE_OUT.tmp" && mv -f "$ZOES_VOICE_OUT.tmp" "$ZOES_VOICE_OUT"
: > "$1"
`

type ptyConsole struct {
	f   *os.File
	pid int
}

func startConsole(exe string, args, env []string, dir string, cols, rows int) (console, error) {
	cmd := exec.Command(exe, args...)
	cmd.Dir = dir
	cmd.Env = env
	f, err := pty.StartWithSize(cmd, &pty.Winsize{Cols: uint16(cols), Rows: uint16(rows)})
	if err != nil {
		return nil, err
	}
	go cmd.Wait()
	return ptyConsole{f, cmd.Process.Pid}, nil
}

func (c ptyConsole) Read(b []byte) (int, error)  { return c.f.Read(b) }
func (c ptyConsole) Write(b []byte) (int, error) { return c.f.Write(b) }

// Close ends the session the process leads, so nothing it started outlives it.
func (c ptyConsole) Close() error {
	proc.EndSession(c.pid, time.Second)
	return c.f.Close()
}
