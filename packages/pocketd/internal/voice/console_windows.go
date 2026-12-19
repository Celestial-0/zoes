package voice

import "pocketd/internal/conpty"

const grabScriptName = "grab.cmd"

const grabScript = "@echo off\r\n" +
	"type \"%~1\" > \"%ZOES_VOICE_OUT%.tmp\"\r\n" +
	"move /y \"%ZOES_VOICE_OUT%.tmp\" \"%ZOES_VOICE_OUT%\" >nul\r\n" +
	"type nul > \"%~1\"\r\n"

type conConsole struct{ c *conpty.Console }

func startConsole(exe string, args, env []string, dir string, cols, rows int) (console, error) {
	c, err := conpty.Start(append([]string{exe}, args...), dir, env, cols, rows)
	if err != nil {
		return nil, err
	}
	return conConsole{c}, nil
}

func (c conConsole) Read(b []byte) (int, error)  { return c.c.Read(b) }
func (c conConsole) Write(b []byte) (int, error) { return c.c.Write(b) }

func (c conConsole) Close() error {
	c.c.Kill()
	return c.c.Close()
}
