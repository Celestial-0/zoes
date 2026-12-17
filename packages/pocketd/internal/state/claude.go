package state

import (
	"path/filepath"
	"strings"

	"pocketd/internal/bots"
)

func parseClaude(argv []string) Launch {
	var mode, model, effort string
	var bypass bool
	scan(argv,
		map[string]*string{"--model": &model, "--permission-mode": &mode, "--effort": &effort},
		map[string]*bool{"--dangerously-skip-permissions": &bypass},
		nil)
	l := Launch{Access: "ask", Model: model, Effort: effort, Bot: botOf(argv)}
	switch {
	case bypass:
		l.Access = "full"
	case mode == "":
		l.Access = "settings"
	default:
		l = Mode(l, mode)
	}
	return l
}

// botOf is the Bot a claude runs as: the run whose preamble file it was given. nil for any other agent.
func botOf(argv []string) *bots.Bot {
	for _, f := range values(argv, "--append-system-prompt-file") {
		if run, ok := runOfPreamble(f); ok {
			return runBot(run)
		}
	}
	return nil
}

// runBot is who run is, by RunBot, or the run alone when pocketd's store can't say.
func runBot(run string) *bots.Bot {
	if RunBot != nil {
		if b := RunBot(run); b != nil {
			return b
		}
	}
	return &bots.Bot{Run: run}
}

// runOfPreamble is the run whose preamble file path is: <state>/bot-runs/<run>/preamble.md.
func runOfPreamble(path string) (string, bool) {
	dir := filepath.Dir(path)
	run := filepath.Base(dir)
	ok := filepath.Base(path) == "preamble.md" && filepath.Base(filepath.Dir(dir)) == "bot-runs" && strings.HasPrefix(run, "run_")
	return run, ok
}

// values are every value argv gives flag before "--", as --flag value or --flag=value.
func values(argv []string, flag string) []string {
	var out []string
	for i := 1; i < len(argv) && argv[i] != "--"; i++ {
		if v, ok := strings.CutPrefix(argv[i], flag+"="); ok {
			out = append(out, v)
		} else if argv[i] == flag && i+1 < len(argv) {
			i++
			out = append(out, argv[i])
		}
	}
	return out
}

var accesses = map[string]string{"default": "ask", "acceptEdits": "edits", "auto": "auto", "bypassPermissions": "full"}

// PermissionMode is the claude permission_mode that Mode reads back as access.
func PermissionMode(access string) string {
	for mode, a := range accesses {
		if a == access {
			return mode
		}
	}
	return ""
}

// Mode applies a claude permission_mode; one it doesn't know leaves l as it was.
func Mode(l Launch, permissionMode string) Launch {
	access, ok := accesses[permissionMode]
	switch {
	case permissionMode == "plan":
		l.Plan = true
	case ok:
		l.Access, l.Plan = access, false
	}
	return l
}
