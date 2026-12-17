package bots

import (
	"path"
	"slices"
	"strings"

	"mvdan.cc/sh/v3/syntax"
)

// Allows says one of rules, a bot's commands without asking, lets command run: the same text, or a rule ending in *
// whose rest of the command can't start another one.
func Allows(rules []string, command string) bool {
	command = plainCommand(command)
	if command == "" {
		return false
	}
	return slices.ContainsFunc(rules, func(rule string) bool {
		prefix, wild := strings.CutSuffix(strings.TrimSpace(rule), "*")
		if !wild {
			return command == rule
		}
		rest, ok := strings.CutPrefix(command, prefix)
		return ok && !strings.ContainsAny(rest, ";&|<>$`()\n\r")
	})
}

// AllowRule is the rule that lets command run again. A command ending in * has none: the rule would read as a prefix.
func AllowRule(command string) (rule string, ok bool) {
	command = plainCommand(command)
	if command == "" || strings.HasSuffix(command, "*") {
		return "", false
	}
	return command, true
}

// shellDirs are where a login shell lives: a file named bash anywhere else may run anything.
var shellDirs = []string{"", "/bin/", "/usr/bin/", "/usr/local/bin/", "/opt/homebrew/bin/"}

// plainCommand is command without the login shell a harness wraps it in: Codex asks about /bin/zsh -lc 'go test',
// where Claude asks about go test.
func plainCommand(command string) string {
	command = strings.TrimSpace(command)
	f, err := syntax.NewParser().Parse(strings.NewReader(command), "")
	if err != nil || len(f.Stmts) != 1 {
		return command
	}
	s := f.Stmts[0]
	call, ok := s.Cmd.(*syntax.CallExpr)
	if !ok || s.Negated || s.Background || len(s.Redirs) > 0 || len(call.Assigns) > 0 || len(call.Args) != 3 {
		return command
	}
	flag := call.Args[1].Lit()
	dir, shell := path.Split(call.Args[0].Lit())
	if !slices.Contains(shellDirs, dir) || !slices.Contains([]string{"sh", "bash", "zsh"}, shell) || flag != "-lc" && flag != "-c" {
		return command
	}
	script, ok := literal(call.Args[2])
	if !ok {
		return command
	}
	return strings.TrimSpace(script)
}

// literal is w's text once its quotes are taken off; false when the shell would expand it.
func literal(w *syntax.Word) (string, bool) {
	var b strings.Builder
	for _, part := range w.Parts {
		switch p := part.(type) {
		case *syntax.Lit:
			if strings.ContainsAny(p.Value, "*?[{~") {
				return "", false
			}
			b.WriteString(unescape(p.Value, false))
		case *syntax.SglQuoted:
			if p.Dollar {
				return "", false
			}
			b.WriteString(p.Value)
		case *syntax.DblQuoted:
			for _, in := range p.Parts {
				l, ok := in.(*syntax.Lit)
				if !ok || p.Dollar {
					return "", false
				}
				b.WriteString(unescape(l.Value, true))
			}
		default:
			return "", false
		}
	}
	return b.String(), true
}
