// Package projectsetup puts a project on this machine: it clones the repository with the machine's own git login,
// or unpacks a bundle the desktop copied here, then lists the folder in the registry. Every step is reported as it
// runs, and a stopped or failed setup leaves no folder it made behind. A folder that already holds the repository is
// listed as it is.
//
// Nothing here moves a credential. Git runs with the machine's own ssh and credential helpers, never prompts, and
// is never handed a key, a token or an agent.
package projectsetup

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"

	"pocketd/internal/move"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

type Registry interface {
	AddProject(path string, repo *proto.RepoConfig) error
	Load() registry.File
}

type Manager struct {
	Registry Registry
	// Env is the environment git runs in, the user's login one; nil is this process's.
	Env func() []string
	// Home is where ~ and the default folder are; empty is the user's home.
	Home string
	// Shared is this machine's shared folder, where a request's staged files may be; empty takes none.
	Shared string

	mu   sync.Mutex
	jobs map[string]*job
}

type job struct {
	cancel context.CancelFunc
	done   chan struct{}
	path   string
}

func New(reg Registry, env func() []string) *Manager { return &Manager{Registry: reg, Env: env} }

type Request struct {
	ID     string
	Origin string
	// Path is the folder to make; empty is ~/code/<repository name>.
	Path   string
	Branch string
	// Bundle is the file on this machine to unpack instead of cloning Origin.
	Bundle string
	// Files is a folder under Shared/handoff whose files are copied into the new checkout. It is removed when the
	// setup ends, whatever the outcome.
	Files string
}

var ErrBusy = errors.New("That setup is already running")

// Start runs req and returns at once; send hears its progress and then exactly one of a result, a failure or a
// cancellation. The messages come from one goroutine, in order. A setup goes on if whoever asked is gone.
func (m *Manager) Start(req Request, send func(any)) error {
	ctx, cancel := context.WithCancel(context.Background())
	j := &job{cancel: cancel, done: make(chan struct{})}
	m.mu.Lock()
	if m.jobs == nil {
		m.jobs = map[string]*job{}
	}
	if m.jobs[req.ID] != nil {
		m.mu.Unlock()
		cancel()
		return ErrBusy
	}
	m.jobs[req.ID] = j
	m.mu.Unlock()
	go func() {
		defer func() {
			m.mu.Lock()
			delete(m.jobs, req.ID)
			m.mu.Unlock()
			cancel()
			close(j.done)
		}()
		m.run(ctx, j, req, send)
	}()
	return nil
}

// Cancel stops the setup named id, if it is running. Its folder is gone once Wait returns.
func (m *Manager) Cancel(id string) {
	m.mu.Lock()
	j := m.jobs[id]
	m.mu.Unlock()
	if j != nil {
		j.cancel()
	}
}

func (m *Manager) Wait(id string, limit time.Duration) {
	m.mu.Lock()
	j := m.jobs[id]
	m.mu.Unlock()
	if j == nil {
		return
	}
	select {
	case <-j.done:
	case <-time.After(limit):
	}
}

func (m *Manager) reserve(j *job, path string) bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	for _, other := range m.jobs {
		if other.path == path {
			return false
		}
	}
	j.path = path
	return true
}

type steps struct {
	id   string
	send func(any)
	list []string
	at   string
}

func (s *steps) start() {
	for _, step := range s.list {
		s.send(proto.NewSetupProgress(s.id, step, proto.SetupWaiting, 0))
	}
}

func (s *steps) now(step string) {
	s.at = step
	s.send(proto.NewSetupProgress(s.id, step, proto.SetupNow, 0))
}

func (s *steps) done(bytes int64) { s.send(proto.NewSetupProgress(s.id, s.at, proto.SetupDone, bytes)) }

func (m *Manager) run(ctx context.Context, j *job, req Request, send func(any)) {
	unbundle := req.Bundle != ""
	s := &steps{id: req.ID, send: send, list: []string{proto.SetupConnect, proto.SetupClone, proto.SetupCheckout}}
	if unbundle {
		s.list = []string{proto.SetupUnpack}
	}
	s.start()
	staged := ""
	// Gone before the setup's last message, so whoever hears it finds the folder gone.
	dropStaged := func() {
		if staged != "" {
			os.RemoveAll(staged)
		}
	}
	defer dropStaged()
	end := func(f *failure) {
		dropStaged()
		if ctx.Err() != nil {
			send(proto.NewSetupCancelled(req.ID))
			return
		}
		if s.at != "" {
			s.send(proto.NewSetupProgress(s.id, s.at, proto.SetupFailed, 0))
		}
		send(proto.NewSetupFailure(req.ID, s.at, f.kind, f.reason))
	}
	if req.Files != "" {
		var err error
		if staged, err = m.stagedDir(req.Files); err != nil {
			end(other("%s", err))
			return
		}
	}
	path, err := m.folder(req)
	if err != nil {
		end(other("%s", err))
		return
	}
	if !m.reserve(j, path) {
		end(other("%s is being set up already", path))
		return
	}
	made, err := claim(path)
	adopted := err != nil && m.holds(ctx, path, req.Origin)
	if err != nil && !adopted {
		end(other("%s", err))
		return
	}
	var copied []string
	finish := func(f *failure) {
		// release empties the folder, and an adopted one is the user's.
		if adopted {
			for _, file := range copied {
				os.Remove(file)
			}
		} else {
			release(path, made)
		}
		end(f)
	}
	var f *failure
	switch {
	case adopted:
	case unbundle:
		f = m.unpack(ctx, s, path, req)
	default:
		f = m.clone(ctx, s, path, req)
	}
	if f == nil && staged != "" {
		if copied, err = copyStaged(ctx, staged, path); err != nil {
			f = other("Couldn't copy the files: %s", err)
		}
	}
	if f == nil && ctx.Err() != nil {
		f = other("Cancelled")
	}
	if f != nil {
		finish(f)
		return
	}
	// Listing the folder is the point of no return: a cancel after it finds a finished project.
	if err := m.Registry.AddProject(path, nil); err != nil {
		finish(other("%s", err))
		return
	}
	dropStaged()
	send(proto.NewSetupResult(req.ID, m.Registry.Load().Repos[path].ID, path))
}

// Check says whether this machine can read origin, as a setup's connect step would, without making anything. A
// check that fails has a reason of one line, safe to show.
func (m *Manager) Check(ctx context.Context, origin string) (access, reason string) {
	if err := checkOrigin(origin); err != nil {
		return proto.SetupOther, err.Error()
	}
	if _, _, _, f := m.connect(ctx, origin); f != nil {
		return f.kind, f.reason
	}
	return proto.SetupAccessOK, ""
}

func (m *Manager) folder(req Request) (string, error) {
	if err := checkOrigin(req.Origin); err != nil {
		return "", err
	}
	if err := checkBranch(req.Branch); err != nil {
		return "", err
	}
	home := m.Home
	if home == "" {
		var err error
		if home, err = os.UserHomeDir(); err != nil {
			return "", errors.New("This machine has no home folder")
		}
	}
	path := req.Path
	for _, part := range strings.FieldsFunc(path, func(r rune) bool { return r == '/' || r == '\\' }) {
		if part == ".." {
			return "", errors.New("The folder must not contain ..")
		}
	}
	switch {
	case path == "":
		name := repoName(req.Origin)
		if name == "" {
			return "", errors.New("Choose a folder: the remote's name can't make one")
		}
		path = filepath.Join(home, "code", name)
	case path == "~" || strings.HasPrefix(path, "~/"):
		path = filepath.Join(home, strings.TrimPrefix(path, "~"))
	}
	path = filepath.Clean(path)
	switch {
	case !filepath.IsAbs(path):
		return "", errors.New("The folder must be an absolute path")
	case path == filepath.Dir(path) || path == filepath.Clean(home):
		return "", errors.New("Choose a new folder, not " + path)
	}
	return path, nil
}

// claim makes path, or finds it as an empty folder. Anything else there is someone's, and is left alone. made says
// whether the folder is new, which decides what release removes.
func claim(path string) (made bool, err error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return false, err
	}
	err = os.Mkdir(path, 0o755)
	if err == nil {
		return true, nil
	}
	entries, rerr := os.ReadDir(path)
	if rerr != nil || len(entries) > 0 {
		return false, fmt.Errorf("%s already exists and isn't empty", path)
	}
	return false, nil
}

// holds says whether path is the top of a checkout of origin with at least one commit.
func (m *Manager) holds(ctx context.Context, path, origin string) bool {
	top, f := m.git(ctx, checkoutWithin, path, "rev-parse", "--is-inside-work-tree", "--show-prefix")
	if f != nil || strings.TrimSpace(top) != "true" {
		return false
	}
	if _, f := m.git(ctx, checkoutWithin, path, "rev-parse", "--verify", "--quiet", "HEAD^{commit}"); f != nil {
		return false
	}
	has, f := m.git(ctx, checkoutWithin, path, "config", "--get", "remote.origin.url")
	return f == nil && move.SameOrigin(has, origin)
}

func release(path string, made bool) {
	if made {
		os.RemoveAll(path)
		return
	}
	entries, _ := os.ReadDir(path)
	for _, e := range entries {
		os.RemoveAll(filepath.Join(path, e.Name()))
	}
}

func (m *Manager) clone(ctx context.Context, s *steps, path string, req Request) *failure {
	s.now(proto.SetupConnect)
	origin, defaultBranch, any, f := m.connect(ctx, req.Origin)
	if f != nil {
		return f
	}
	s.done(0)
	s.now(proto.SetupClone)
	if _, f := m.git(ctx, cloneWithin, "", "clone", "-q", "--no-checkout", "--", origin, path); f != nil {
		return f
	}
	s.done(size(filepath.Join(path, ".git")))
	s.now(proto.SetupCheckout)
	if any {
		branch := req.Branch
		if branch == "" {
			branch = defaultBranch
		}
		if f := m.checkout(ctx, path, branch); f != nil {
			return f
		}
	}
	s.done(0)
	return nil
}

// connect reads the remote's refs, which proves this machine can reach and read it, and returns the address that
// worked: a GitHub SSH remote this machine can't use is tried once as HTTPS.
func (m *Manager) connect(ctx context.Context, origin string) (used, branch string, any bool, f *failure) {
	tries := []string{origin}
	if https, ok := githubHTTPS(origin); ok {
		tries = append(tries, https)
	}
	for _, url := range tries {
		var out string
		if out, f = m.git(ctx, connectWithin, "", "ls-remote", "--symref", "--", url, "HEAD"); f == nil {
			branch, any = symref(out)
			return url, branch, any, nil
		}
		if ctx.Err() != nil {
			break
		}
	}
	return "", "", false, f
}

func (m *Manager) checkout(ctx context.Context, path, branch string) *failure {
	if branch == "" {
		return other("The remote has no default branch")
	}
	if _, f := m.git(ctx, checkoutWithin, path, "rev-parse", "--verify", "--quiet", "refs/remotes/origin/"+branch); f != nil {
		return other("The branch %s isn't on the remote", branch)
	}
	// No hooks: the repository is someone else's.
	_, f := m.git(ctx, checkoutWithin, path, "-c", "core.hooksPath="+os.DevNull, "checkout", "-q", branch, "--")
	return f
}

func (m *Manager) unpack(ctx context.Context, s *steps, path string, req Request) *failure {
	s.now(proto.SetupUnpack)
	if !filepath.IsAbs(req.Bundle) {
		return other("The bundle's path must be absolute")
	}
	heads, f := m.git(ctx, connectWithin, "", "bundle", "list-heads", req.Bundle)
	if f != nil {
		return f
	}
	branch, f := bundleBranch(heads, req.Branch)
	if f != nil {
		return f
	}
	// The bundle holds branches, not a HEAD. They are fetched into a repository whose HEAD is on a branch it will
	// never have, so no fetch lands on the checked-out one.
	for _, step := range [][]string{
		{"init", "-q"},
		{"symbolic-ref", "HEAD", "refs/heads/zoes-unpack"},
		{"fetch", "-q", "--", req.Bundle, "+refs/heads/*:refs/heads/*"},
		{"remote", "add", "origin", req.Origin},
		{"-c", "core.hooksPath=" + os.DevNull, "checkout", "-q", branch, "--"},
	} {
		if _, f := m.git(ctx, cloneWithin, path, step...); f != nil {
			return f
		}
	}
	s.done(size(filepath.Join(path, ".git")))
	return nil
}

// bundleBranch is the branch to check out of a bundle's `list-heads`: want, else the bundle's HEAD, else its first.
func bundleBranch(heads, want string) (string, *failure) {
	var branches []string
	var head string
	oids := map[string]string{}
	for _, line := range strings.Split(heads, "\n") {
		oid, ref, ok := strings.Cut(strings.TrimSpace(line), " ")
		if !ok {
			continue
		}
		if name, ok := strings.CutPrefix(ref, "refs/heads/"); ok {
			branches = append(branches, name)
			oids[name] = oid
		} else if ref == "HEAD" {
			head = oid
		}
	}
	switch {
	case want != "":
		if !slices.Contains(branches, want) {
			return "", other("The bundle has no branch %s", want)
		}
		return want, nil
	case len(branches) == 0:
		return "", other("The bundle holds no branch")
	}
	for _, b := range branches {
		if head != "" && oids[b] == head {
			return b, nil
		}
	}
	return branches[0], nil
}
