package bots

import "testing"

func TestARuleAllowsItsCommandAndNothingThatCouldRunAnother(t *testing.T) {
	for _, c := range []struct {
		name, rule, command string
		want                bool
	}{
		{"the same command", "go test ./...", "go test ./...", true},
		{"a longer command", "go test ./...", "go test ./... -run X", false},
		{"a shorter command", "go test ./...", "go test", false},
		{"a trailing star", "go test *", "go test ./... -run X", true},
		{"a trailing star with nothing after it", "go test*", "go test", true},
		{"a star whose prefix differs", "go test *", "go vet ./...", false},
		{"a star in the middle is only text", "go * ./...", "go vet ./...", false},
		{"a star with another command after it", "go test *", "go test ./...; rm -rf /", false},
		{"a star with a command inside it", "go test *", "go test $(rm -rf /)", false},
		{"a star with backticks", "go test *", "go test `rm -rf /`", false},
		{"a star with a pipe", "go test *", "go test ./... | sh", false},
		{"a star with a second line", "go test *", "go test\nrm -rf /", false},
		{"a star with a redirect", "echo *", "echo x > /etc/hosts", false},
		{"an exact rule with a pipe", "cat a | wc -l", "cat a | wc -l", true},
		{"Codex's login shell", "go test ./...", "/bin/zsh -lc 'go test ./...'", true},
		{"Codex's login shell, double quoted", `grep "a b" f`, `bash -lc "grep \"a b\" f"`, true},
		{"a login shell that expands", "go test $X", `bash -lc "go test $X"`, false},
		{"a star against a login shell hiding a second command", "go test *", "bash -lc 'go test; rm -rf /'", false},
		{"a glob the outer shell fills in", "cat *.go", `bash -lc cat\ *.go`, false},
		{"a quoted glob", "cat *.go", "bash -lc 'cat *.go'", true},
		{"a file of the project named as a shell", "go test", "./bash -lc 'go test'", false},
		{"a file elsewhere named as a shell", "go test", "/tmp/x/bash -lc 'go test'", false},
		{"a login shell with something after it", "go test", "bash -lc 'go test' && rm -rf /", false},
		{"no command", "*", "", false},
	} {
		if got := Allows([]string{"unrelated", c.rule}, c.command); got != c.want {
			t.Errorf("%s: %q on %q is %v, want %v", c.name, c.rule, c.command, got, c.want)
		}
	}
}

func TestACommandSavedFromOneHarnessAllowsItOnAnother(t *testing.T) {
	const claude, codex = "go test ./...", "/bin/zsh -lc 'go test ./...'"
	for _, c := range [][2]string{{claude, codex}, {codex, claude}} {
		rule, ok := AllowRule(c[0])
		if !ok || !Allows([]string{rule}, c[1]) {
			t.Errorf("a rule saved from %q doesn't allow %q", c[0], c[1])
		}
	}
}

func TestACommandEndingInAStarCantBeSavedAsARule(t *testing.T) {
	for _, command := range []string{"rm build/*", "", "  "} {
		if rule, ok := AllowRule(command); ok {
			t.Errorf("%q became the rule %q", command, rule)
		}
	}
}
