package projectsetup

import (
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"sync"
	"testing"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

func sh(t *testing.T, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = dir
	cmd.Env = hermetic(filepath.Join(t.TempDir(), "gitconfig"))
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func hermetic(globalConfig string) []string {
	return append(os.Environ(), "GIT_CONFIG_GLOBAL="+globalConfig, "GIT_CONFIG_NOSYSTEM=1", "GIT_AUTHOR_NAME=t", "GIT_AUTHOR_EMAIL=t@example.com",
		"GIT_COMMITTER_NAME=t", "GIT_COMMITTER_EMAIL=t@example.com", "GIT_SSH_COMMAND=")
}

func bare(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	work := filepath.Join(root, "work")
	sh(t, root, "init", "-q", "-b", "main", work)
	write(t, filepath.Join(work, "a.txt"), "one\n")
	sh(t, work, "add", ".")
	sh(t, work, "commit", "-q", "-m", "one")
	sh(t, work, "checkout", "-q", "-b", "feat")
	write(t, filepath.Join(work, "b.txt"), "two\n")
	sh(t, work, "add", ".")
	sh(t, work, "commit", "-q", "-m", "two")
	sh(t, work, "checkout", "-q", "main")
	remote := filepath.Join(root, "remote.git")
	sh(t, root, "clone", "-q", "--bare", work, remote)
	return remote
}

func write(t *testing.T, path, text string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

type rig struct {
	t      *testing.T
	m      *Manager
	reg    *registry.Registry
	home   string
	mu     sync.Mutex
	got    []any
	onSend func(any)
}

func newRig(t *testing.T, gitConfig string) *rig {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	r := &rig{t: t, reg: reg, home: t.TempDir()}
	cfg := filepath.Join(t.TempDir(), "gitconfig")
	write(t, cfg, "[url \"file:///\"]\n\tinsteadOf = https://fixture.invalid/\n"+gitConfig)
	r.m = &Manager{Registry: reg, Home: r.home, Env: func() []string { return hermetic(cfg) }}
	return r
}

func (r *rig) send(msg any) {
	r.mu.Lock()
	r.got = append(r.got, msg)
	hook := r.onSend
	r.mu.Unlock()
	if hook != nil {
		hook(msg)
	}
}

func (r *rig) run(req Request) []any {
	r.t.Helper()
	if err := r.m.Start(req, r.send); err != nil {
		r.t.Fatal(err)
	}
	r.m.Wait(req.ID, 60*time.Second)
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.got
}

func last[T any](t *testing.T, msgs []any) T {
	t.Helper()
	v, ok := msgs[len(msgs)-1].(T)
	if !ok {
		t.Fatalf("the last message is %#v", msgs[len(msgs)-1])
	}
	return v
}

func progress(msgs []any) []string {
	var out []string
	for _, m := range msgs {
		if p, ok := m.(proto.SetupProgress); ok {
			out = append(out, p.Step+":"+p.State)
		}
	}
	return out
}

func TestACloneReportsEachStepAndListsTheFolderAsAProject(t *testing.T) {
	r := newRig(t, "")
	remote := bare(t)
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + remote, Path: dest})
	want := []string{"connect:waiting", "clone:waiting", "checkout:waiting", "connect:now", "connect:done", "clone:now", "clone:done", "checkout:now", "checkout:done"}
	if got := progress(msgs); !reflect.DeepEqual(got, want) {
		t.Fatalf("steps %v, want %v", got, want)
	}
	done := last[proto.SetupResult](t, msgs)
	if done.Path != dest || done.RequestID != "s1" {
		t.Fatalf("%+v", done)
	}
	if b, err := os.ReadFile(filepath.Join(dest, "a.txt")); err != nil || string(b) != "one\n" {
		t.Fatalf("a.txt = %q, %v", b, err)
	}
	if got := sh(t, dest, "symbolic-ref", "--short", "HEAD"); got != "main" {
		t.Fatalf("on %s, want the remote's default branch", got)
	}
	if got := sh(t, dest, "remote", "get-url", "origin"); got != "https://fixture.invalid"+remote {
		t.Fatalf("origin %s", got)
	}
	listed := r.reg.List().Projects
	if len(listed) != 1 || listed[0].Path != dest || listed[0].ID != done.ProjectID || done.ProjectID == "" {
		t.Fatalf("registry %+v, reply %+v", listed, done)
	}
	for _, m := range msgs {
		if p, ok := m.(proto.SetupProgress); ok && p.Step == "clone" && p.State == "done" && p.Bytes == 0 {
			t.Errorf("the clone reports no size: %+v", p)
		}
	}
}

func TestACloneChecksOutTheBranchItIsGiven(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest, Branch: "feat"})
	last[proto.SetupResult](t, msgs)
	if got := sh(t, dest, "symbolic-ref", "--short", "HEAD"); got != "feat" {
		t.Fatalf("on %s", got)
	}
	if _, err := os.Stat(filepath.Join(dest, "b.txt")); err != nil {
		t.Fatal(err)
	}
}

func TestABranchTheRemoteLacksFailsTheCheckoutAndRemovesTheFolder(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest, Branch: "nope"})
	f := last[proto.SetupFailure](t, msgs)
	if f.Step != "checkout" || f.Kind != "other" || !strings.Contains(f.Reason, "nope") {
		t.Fatalf("%+v", f)
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("the half-made folder is still there: %v", err)
	}
}

func TestAMissingRemoteFailsTheConnectStepWithOneLine(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + filepath.Join(t.TempDir(), "missing.git"), Path: dest})
	f := last[proto.SetupFailure](t, msgs)
	if f.Step != "connect" || f.Kind != "other" || f.Reason == "" || strings.Contains(f.Reason, "\n") {
		t.Fatalf("%+v", f)
	}
	if got, want := progress(msgs), []string{"connect:waiting", "clone:waiting", "checkout:waiting", "connect:now", "connect:failed"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("steps %v, want %v", got, want)
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("a failed setup left %s: %v", dest, err)
	}
	if n := len(r.reg.List().Projects); n != 0 {
		t.Fatalf("%d projects listed", n)
	}
}

func TestAFolderWithFilesInItIsLeftAloneAndRefused(t *testing.T) {
	r := newRig(t, "")
	dest := t.TempDir()
	write(t, filepath.Join(dest, "mine.txt"), "keep\n")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest})
	f := last[proto.SetupFailure](t, msgs)
	if f.Kind != "other" || f.Step != "" || !strings.Contains(f.Reason, "isn't empty") {
		t.Fatalf("%+v", f)
	}
	if b, err := os.ReadFile(filepath.Join(dest, "mine.txt")); err != nil || string(b) != "keep\n" {
		t.Fatalf("mine.txt = %q, %v", b, err)
	}
}

func TestAnEmptyFolderIsClonedIntoAndKept(t *testing.T) {
	r := newRig(t, "")
	dest := t.TempDir()
	last[proto.SetupResult](t, r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest}))
	if _, err := os.Stat(filepath.Join(dest, "a.txt")); err != nil {
		t.Fatal(err)
	}
}

func TestACancelBetweenStepsStopsTheCloneAndRemovesTheFolder(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	r.onSend = func(m any) {
		if p, ok := m.(proto.SetupProgress); ok && p.Step == "clone" && p.State == "now" {
			r.m.Cancel("s1")
		}
	}
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest})
	if c := last[proto.SetupCancelled](t, msgs); c.RequestID != "s1" {
		t.Fatalf("%+v", c)
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("the half-made folder is still there: %v", err)
	}
	if n := len(r.reg.List().Projects); n != 0 {
		t.Fatalf("%d projects listed", n)
	}
}

func TestACancelAfterTheProjectIsListedChangesNothing(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t), Path: dest})
	r.m.Cancel("s1")
	last[proto.SetupResult](t, msgs)
	if _, err := os.Stat(filepath.Join(dest, "a.txt")); err != nil {
		t.Fatal(err)
	}
}

func TestTheSameRequestOrFolderCannotRunTwice(t *testing.T) {
	r := newRig(t, "")
	release := make(chan struct{})
	started := make(chan struct{})
	var once sync.Once
	r.onSend = func(m any) {
		if p, ok := m.(proto.SetupProgress); ok && p.State == "now" {
			once.Do(func() { close(started) })
			<-release
		}
	}
	remote := "https://fixture.invalid" + bare(t)
	dest := filepath.Join(t.TempDir(), "proj")
	if err := r.m.Start(Request{ID: "s1", Origin: remote, Path: dest}, r.send); err != nil {
		t.Fatal(err)
	}
	<-started
	if err := r.m.Start(Request{ID: "s1", Origin: remote, Path: filepath.Join(t.TempDir(), "other")}, func(any) {}); err != ErrBusy {
		t.Errorf("the same request id: %v", err)
	}
	var second []any
	if err := r.m.Start(Request{ID: "s2", Origin: remote, Path: dest}, func(m any) { second = append(second, m) }); err != nil {
		t.Fatal(err)
	}
	r.m.Wait("s2", 30*time.Second)
	if f := last[proto.SetupFailure](t, second); !strings.Contains(f.Reason, "being set up") {
		t.Errorf("the same folder: %+v", f)
	}
	close(release)
	r.m.Wait("s1", 60*time.Second)
}

func TestAGitHubSshRemoteThatFailsIsTriedOnceOverHttps(t *testing.T) {
	remote := bare(t)
	// What the host's git does with the two addresses: ssh finds nothing, https reaches the repository.
	r := newRig(t, "[url \"file:///nowhere/\"]\n\tinsteadOf = git@github.com:\n[url \"file://"+filepath.Dir(remote)+"/\"]\n\tinsteadOf = https://github.com/\n")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "s1", Origin: "git@github.com:remote.git", Path: dest})
	last[proto.SetupResult](t, msgs)
	if got := sh(t, dest, "remote", "get-url", "origin"); got != "https://github.com/remote.git" {
		t.Fatalf("origin %s, want the address that worked", got)
	}
	if _, err := os.Stat(filepath.Join(dest, "a.txt")); err != nil {
		t.Fatal(err)
	}
}

func TestAnAddressThatIsNotGitHubSshIsNotRetried(t *testing.T) {
	remote := bare(t)
	r := newRig(t, "[url \"file:///nowhere/\"]\n\tinsteadOf = git@example.com:\n[url \"file://"+filepath.Dir(remote)+"/\"]\n\tinsteadOf = https://example.com/\n")
	msgs := r.run(Request{ID: "s1", Origin: "git@example.com:remote.git", Path: filepath.Join(t.TempDir(), "proj")})
	if f := last[proto.SetupFailure](t, msgs); f.Step != "connect" {
		t.Fatalf("%+v", f)
	}
}

func TestTheDefaultFolderIsCodeAndTheRepositoryName(t *testing.T) {
	r := newRig(t, "")
	msgs := r.run(Request{ID: "s1", Origin: "https://fixture.invalid" + bare(t) + "/../remote.git"})
	done := last[proto.SetupResult](t, msgs)
	if want := filepath.Join(r.home, "code", "remote"); done.Path != want {
		t.Fatalf("path %s, want %s", done.Path, want)
	}
	msgs = r.run(Request{ID: "s2", Origin: "https://fixture.invalid" + bare(t), Path: "~/elsewhere/p"})
	if got, want := last[proto.SetupResult](t, msgs).Path, filepath.Join(r.home, "elsewhere", "p"); got != want {
		t.Fatalf("path %s, want %s", got, want)
	}
}

func TestAnOriginWithALoginInItIsRefusedBeforeAnythingRuns(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	for _, origin := range []string{"https://ghp_secret@github.com/o/r.git", "https://user:pw@example.com/r.git", "--upload-pack=touch /tmp/x", ""} {
		r.got = nil
		msgs := r.run(Request{ID: "s1", Origin: origin, Path: dest})
		f := last[proto.SetupFailure](t, msgs)
		if f.Kind != "other" || f.Step != "" || strings.Contains(f.Reason, "ghp_secret") || strings.Contains(f.Reason, "pw@") {
			t.Errorf("%q: %+v", origin, f)
		}
		if _, err := os.Stat(dest); !os.IsNotExist(err) {
			t.Errorf("%q made %s", origin, dest)
		}
	}
}

func TestGitIsNeverLeftWaitingForInput(t *testing.T) {
	m := &Manager{Env: func() []string { return []string{"GIT_SSH_COMMAND=ssh -i /home/me/key"} }}
	env := strings.Join(m.gitEnv(), "\n")
	for _, want := range []string{"GIT_TERMINAL_PROMPT=0", "GIT_SSH_COMMAND=ssh -i /home/me/key -o BatchMode=yes -o ForwardAgent=no", "LC_ALL=C"} {
		if !strings.Contains(env, want) {
			t.Errorf("%q missing from %s", want, env)
		}
	}
}

// bundleOf is feat's history alone in a bundle, as the desktop packs it: branches and no HEAD.
func bundleOf(t *testing.T, remote string) string {
	t.Helper()
	file := filepath.Join(t.TempDir(), "history.bundle")
	sh(t, remote, "bundle", "create", "-q", file, "refs/heads/feat")
	return file
}

func TestAnUnbundleUnpacksTheBranchSetsOriginAndListsTheProject(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "u1", Bundle: bundleOf(t, bare(t)), Origin: "git@github.com:o/r.git", Path: dest})
	if got, want := progress(msgs), []string{"unpack:waiting", "unpack:now", "unpack:done"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("steps %v, want %v", got, want)
	}
	done := last[proto.SetupResult](t, msgs)
	if got := sh(t, dest, "symbolic-ref", "--short", "HEAD"); got != "feat" {
		t.Fatalf("on %s", got)
	}
	if got := sh(t, dest, "remote", "get-url", "origin"); got != "git@github.com:o/r.git" {
		t.Fatalf("origin %s", got)
	}
	if got := sh(t, dest, "status", "--porcelain"); got != "" {
		t.Fatalf("the work tree isn't clean:\n%s", got)
	}
	if b, err := os.ReadFile(filepath.Join(dest, "b.txt")); err != nil || string(b) != "two\n" {
		t.Fatalf("b.txt = %q, %v", b, err)
	}
	if got := sh(t, dest, "rev-list", "--count", "HEAD"); got != "2" {
		t.Fatalf("%s commits, want the whole history", got)
	}
	if l := r.reg.List().Projects; len(l) != 1 || l[0].ID != done.ProjectID || l[0].Path != dest {
		t.Fatalf("registry %+v, reply %+v", l, done)
	}
}

func TestAnUnbundleWithoutABundleOrABranchItLacksFailsAndLeavesNothing(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	msgs := r.run(Request{ID: "u1", Bundle: filepath.Join(t.TempDir(), "none.bundle"), Origin: "git@github.com:o/r.git", Path: dest})
	if f := last[proto.SetupFailure](t, msgs); f.Step != "unpack" || f.Kind != "other" {
		t.Fatalf("%+v", f)
	}
	msgs = r.run(Request{ID: "u2", Bundle: bundleOf(t, bare(t)), Origin: "git@github.com:o/r.git", Path: dest, Branch: "nope"})
	if f := last[proto.SetupFailure](t, msgs); !strings.Contains(f.Reason, "nope") {
		t.Fatalf("%+v", f)
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("a failed unpack left %s: %v", dest, err)
	}
}

func TestAnUnbundleCancelledInTheMiddleRemovesItsFolder(t *testing.T) {
	r := newRig(t, "")
	dest := filepath.Join(t.TempDir(), "proj")
	r.onSend = func(m any) {
		if p, ok := m.(proto.SetupProgress); ok && p.State == "now" {
			r.m.Cancel("u1")
		}
	}
	msgs := r.run(Request{ID: "u1", Bundle: bundleOf(t, bare(t)), Origin: "git@github.com:o/r.git", Path: dest})
	last[proto.SetupCancelled](t, msgs)
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		t.Fatalf("the half-made folder is still there: %v", err)
	}
}
