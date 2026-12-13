package projectsetup

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io/fs"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"time"
	"unicode"

	"pocketd/internal/gitcmd"
	"pocketd/internal/proto"
)

// A step's own limit; a clone of a big repository is the slow one.
const (
	connectWithin  = time.Minute
	cloneWithin    = 15 * time.Minute
	checkoutWithin = 5 * time.Minute
)

type failure struct {
	kind   string
	reason string
}

func (f *failure) Error() string { return f.reason }

func other(format string, args ...any) *failure {
	return &failure{proto.SetupOther, fmt.Sprintf(format, args...)}
}

// githubHTTPS is the HTTPS form of a GitHub SSH URL, which a host with no key for GitHub can still read when the
// repository is public or when its own `gh` login covers it; false for any other URL.
func githubHTTPS(origin string) (string, bool) {
	origin = strings.TrimSpace(origin)
	for _, prefix := range []string{"git@github.com:", "ssh://git@github.com/"} {
		if path, ok := strings.CutPrefix(origin, prefix); ok && path != "" {
			return "https://github.com/" + strings.TrimSuffix(strings.TrimRight(path, "/"), ".git") + ".git", true
		}
	}
	return "", false
}

func checkOrigin(origin string) error {
	if origin == "" || origin != strings.TrimSpace(origin) || strings.HasPrefix(origin, "-") || strings.ContainsFunc(origin, func(r rune) bool { return unicode.IsControl(r) || unicode.IsSpace(r) }) {
		return errors.New("That isn't a git address")
	}
	if !strings.Contains(origin, "://") {
		host, path, ok := strings.Cut(origin, ":")
		if ok && host != "" && host != "file" && host != "ext" && path != "" && !strings.ContainsAny(host, "/\\:") && !strings.HasPrefix(path, ":") {
			return nil
		}
		return errors.New("Use an SSH, HTTPS, HTTP or git remote")
	}
	u, err := url.Parse(origin)
	if err != nil || u.Hostname() == "" || u.Path == "" || u.Path == "/" {
		return errors.New("That isn't a git address")
	}
	switch u.Scheme {
	case "http", "https", "git":
		if u.User != nil {
			return errors.New("The remote has a login in its address; remove it and try again")
		}
	case "ssh":
		if _, password := u.User.Password(); password {
			return errors.New("The remote has a login in its address; remove it and try again")
		}
	default:
		return errors.New("Use an SSH, HTTPS, HTTP or git remote")
	}
	return nil
}

func checkBranch(branch string) error {
	if strings.HasPrefix(branch, "-") || strings.ContainsFunc(branch, func(r rune) bool { return unicode.IsControl(r) || unicode.IsSpace(r) }) {
		return fmt.Errorf("%q isn't a branch name", branch)
	}
	return nil
}

func repoName(origin string) string {
	origin = strings.TrimRight(strings.TrimSpace(origin), "/")
	origin = strings.TrimSuffix(origin, ".git")
	if i := strings.LastIndexAny(origin, "/:\\"); i >= 0 {
		origin = origin[i+1:]
	}
	if origin == "." || origin == ".." {
		return ""
	}
	return origin
}

var noAccess = []string{
	"permission denied (",
	"authentication failed",
	"could not read username",
	"could not read password",
	"terminal prompts disabled",
	"repository not found",
	"access denied",
	"returned error: 401",
	"returned error: 403",
	"invalid username or password",
}

var userinfo = regexp.MustCompile(`://[^/@\s]+@`)

func classify(stderr string) *failure {
	lines := informative(stderr)
	if !strings.Contains(strings.ToLower(stderr), "host key verification failed") {
		for _, line := range lines {
			lower := strings.ToLower(line)
			if slices.ContainsFunc(noAccess, func(marker string) bool { return strings.Contains(lower, marker) }) {
				return &failure{proto.SetupNoAccess, clip(plain(line))}
			}
		}
	}
	for _, line := range lines {
		if plain(line) != line {
			return &failure{proto.SetupOther, clip(plain(line))}
		}
	}
	if len(lines) == 0 {
		return &failure{proto.SetupOther, "git failed"}
	}
	return &failure{proto.SetupOther, clip(lines[0])}
}

func plain(line string) string {
	for _, label := range []string{"fatal: ", "ERROR: ", "error: ", "remote: "} {
		if rest, ok := strings.CutPrefix(line, label); ok {
			return rest
		}
	}
	return line
}

func informative(stderr string) []string {
	var out []string
	for _, line := range strings.Split(stderr, "\n") {
		line = strings.TrimSpace(line)
		switch {
		case line == "", strings.HasPrefix(line, "fatal: Could not read from remote repository"), strings.HasPrefix(line, "Please make sure you have"), line == "and the repository exists.":
		default:
			out = append(out, line)
		}
	}
	return out
}

func clip(line string) string {
	line = userinfo.ReplaceAllString(line, "://")
	if r := []rune(line); len(r) > 200 {
		line = string(r[:200]) + "…"
	}
	return line
}

// git runs git with args in dir ("" for none) and the host's own login environment, plus what keeps it from ever
// waiting for input: no password prompt, no ssh question, no credential-manager window.
func (m *Manager) git(ctx context.Context, within time.Duration, dir string, args ...string) (string, *failure) {
	ctx, cancel := context.WithTimeout(ctx, within)
	defer cancel()
	cmd := gitcmd.CommandContext(ctx, args...)
	cmd.Dir = dir
	cmd.Env = m.gitEnv()
	ownGroup(cmd)
	var out, errOut bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &errOut
	cmd.WaitDelay = 5 * time.Second
	err := cmd.Run()
	switch {
	case err == nil:
		return out.String(), nil
	case ctx.Err() != nil:
		return "", &failure{proto.SetupOther, ctx.Err().Error()}
	case errOut.Len() == 0:
		return "", other("git %s: %v", args[0], err)
	}
	return "", classify(errOut.String())
}

func (m *Manager) gitEnv() []string {
	env := os.Environ()
	if m.Env != nil {
		env = m.Env()
	}
	ssh := sshCommand(env)
	return append(env, "GIT_TERMINAL_PROMPT=0", "GCM_INTERACTIVE=never", "GIT_SSH_COMMAND="+ssh+" -o BatchMode=yes -o ForwardAgent=no", "LC_ALL=C", "LANGUAGE=C")
}

// sshCommand is the ssh the user's own setup names, so a key or config they chose for git still applies.
func sshCommand(env []string) string {
	for _, kv := range env {
		if v, ok := strings.CutPrefix(kv, "GIT_SSH_COMMAND="); ok && v != "" {
			return v
		}
	}
	cmd := exec.Command("git", "config", "--get", "core.sshCommand")
	cmd.Dir, cmd.Env = os.TempDir(), env
	if out, err := cmd.Output(); err == nil && len(bytes.TrimSpace(out)) > 0 {
		return strings.TrimSpace(string(out))
	}
	return "ssh"
}

func symref(lsRemote string) (branch string, any bool) {
	for _, line := range strings.Split(lsRemote, "\n") {
		if line == "" {
			continue
		}
		any = true
		if rest, ok := strings.CutPrefix(line, "ref: refs/heads/"); ok {
			branch, _, _ = strings.Cut(rest, "\t")
		}
	}
	return branch, any
}

func size(dir string) int64 {
	var n int64
	filepath.WalkDir(dir, func(_ string, d fs.DirEntry, err error) error {
		if err == nil && d.Type().IsRegular() {
			if info, err := d.Info(); err == nil {
				n += info.Size()
			}
		}
		return nil
	})
	return n
}
