package voice

import (
	"context"
	"encoding/json"
	"errors"
	"os/exec"
	"time"
)

const (
	checkWait = 10 * time.Second
	checkKeep = 30 * time.Second
)

// Check is nil when Claude Code is installed and signed in with a Claude.ai account, the only login /voice takes.
// The answer is kept for 30 seconds.
func (v *Voice) Check(ctx context.Context) error {
	v.checkMu.Lock()
	defer v.checkMu.Unlock()
	if !v.checkedAt.IsZero() && time.Since(v.checkedAt) < checkKeep {
		return v.checked
	}
	err := v.check(ctx)
	if ctx.Err() == nil {
		v.checked, v.checkedAt = err, time.Now()
	}
	return err
}

func (v *Voice) check(ctx context.Context) error {
	exe, env, err := v.cfg.Find()
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(ctx, checkWait)
	defer cancel()
	cmd := exec.CommandContext(ctx, exe, "auth", "status")
	cmd.Env = env
	// A signed-out claude may print its status and still exit non-zero.
	out, _ := cmd.Output()
	return usable(out)
}

func usable(out []byte) error {
	var s struct {
		LoggedIn   bool   `json:"loggedIn"`
		AuthMethod string `json:"authMethod"`
	}
	switch {
	case json.Unmarshal(out, &s) != nil:
		return errors.New("Couldn't read Claude Code's sign-in status")
	case !s.LoggedIn:
		return errors.New("Sign in to Claude Code with a Claude.ai account to use voice")
	case s.AuthMethod != "claude.ai":
		return errors.New("Voice needs Claude Code signed in with a Claude.ai account, not an API key")
	}
	return nil
}
