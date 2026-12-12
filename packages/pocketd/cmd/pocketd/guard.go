package main

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/daemon"
	"pocketd/internal/proc"
	"pocketd/internal/providers"
	"pocketd/internal/statedb"
)

// guard is the bots plugin's PreToolUse hook: it prints a deny or an ask for what a bot run leaves to the owner, and
// nothing otherwise. The run comes from ANYWHERE_RUN and is trusted only when pocketd's record of it names this
// hook's session and the claude above it; pocketd.db is opened read-only, and a claimed run whose record names
// another session or claude is reported to pocketd over sock. The hook names this binary and pocketd's
// home when the plugin is extracted.
func guard(sock, arg string) error {
	bots.SecretsUnder(filepath.Join(arg, "state"))
	input, err := io.ReadAll(os.Stdin)
	if err != nil {
		return nil
	}
	os.Stdout.Write(answer(input, func() bots.Session {
		var c bots.Call
		json.Unmarshal(input, &c)
		run := os.Getenv("ANYWHERE_RUN")
		s := session(arg, run, c.SessionID)
		if s.Mismatch != "" {
			pid, _, _ := nearestClaude()
			reportMismatch(sock, run, c.SessionID, pid)
		}
		return s
	}, guardDeadline))
	return nil
}

// guardDeadline is how long the guard may take. Claude runs the tool unchecked when the hook passes its timeout, so
// the guard answers well inside it.
const guardDeadline = bots.HookTimeout / 6

// answer is the hook's output for input in the session load gives, or a deny when the two haven't finished within
// limit: a guard that can't check a call in time refuses it, and says how to make it checkable.
func answer(input []byte, load func() bots.Session, limit time.Duration) []byte {
	done := make(chan []byte, 1)
	go func() { done <- bots.Hook(input, load()) }()
	select {
	case out := <-done:
		return out
	case <-time.After(limit):
		out, _ := json.Marshal(map[string]any{"hookSpecificOutput": map[string]string{
			"hookEventName": "PreToolUse", "permissionDecision": "deny",
			"permissionDecisionReason": fmt.Sprintf("The guard could not check this call within %v, so it is denied. "+
				"Split the command into shorter ones and run them one at a time.", limit),
		}})
		return out
	}
}

// session is the run this hook runs for, or a session that fails closed.
func session(home, run, sid string) bots.Session {
	if run == "" {
		return bots.Session{Git: bots.LocalGit}
	}
	db, err := statedb.OpenReadOnly(home)
	if err != nil {
		return bots.Session{Git: bots.LocalGit}
	}
	defer db.Close()
	st := filepath.Join(home, "state")
	return bots.LoadSession(botstore.OpenReadOnly(db, st), st, run, sid, nearestClaude)
}

// nearestClaude is the claude nearest above this hook, with its start time: a claude a bot runs from its Bash is
// nearer than the bot's own, and `pocketd pipe` is no claude.
func nearestClaude() (int, int64, bool) {
	pid := os.Getppid()
	for range 16 {
		if pid <= 1 {
			return 0, 0, false
		}
		if p, err := proc.Read(pid); err == nil && daemon.Provider(p.Argv) == providers.Claude.ID {
			started, err := proc.Started(pid)
			return pid, started, err == nil
		}
		parent, err := proc.Parent(pid)
		if err != nil {
			return 0, 0, false
		}
		pid = parent
	}
	return 0, 0, false
}
