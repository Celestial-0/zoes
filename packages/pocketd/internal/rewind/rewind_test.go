package rewind

import (
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/checkpoint"
	"pocketd/internal/hub"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

func isolated() []string {
	return append(os.Environ(), "GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_NOSYSTEM=1",
		"GIT_AUTHOR_NAME=t", "GIT_AUTHOR_EMAIL=t@t", "GIT_COMMITTER_NAME=t", "GIT_COMMITTER_EMAIL=t@t",
		// A commit of many files would start a gc in the background that outlives the test's temp dir.
		"GIT_CONFIG_COUNT=2", "GIT_CONFIG_KEY_0=gc.auto", "GIT_CONFIG_VALUE_0=0", "GIT_CONFIG_KEY_1=maintenance.auto", "GIT_CONFIG_VALUE_1=false")
}

func sh(t testing.TB, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-C", dir}, args...)...)
	cmd.Env = isolated()
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func write(t testing.TB, dir, path, text string) {
	t.Helper()
	full := filepath.Join(dir, path)
	if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(full, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

func read(dir, path string) string {
	b, err := os.ReadFile(filepath.Join(dir, path))
	if err != nil {
		return "<missing>"
	}
	return string(b)
}

// driver is a chat whose conversation rewinds as told, or fails to.
type driver struct {
	mu     sync.Mutex
	point  string
	rewind []string
	fail   error
	// stop ends the turn under way when the rewind interrupts it.
	stop func()
}

func (*driver) Prompt(string) error                { return nil }
func (d *driver) Interrupt() error                 { go d.stop(); return nil }
func (*driver) Compact() error                     { return nil }
func (*driver) Settings(string, string) error      { return nil }
func (*driver) Commands() ([]proto.Command, error) { return nil, nil }
func (*driver) Access(string) error                { return nil }
func (*driver) Close()                             {}
func (d *driver) Point() string {
	d.mu.Lock()
	defer d.mu.Unlock()
	return d.point
}
func (d *driver) Rewind(point string, to agent.RewindTo) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	if d.fail != nil {
		return d.fail
	}
	d.rewind = append(d.rewind, point+"|"+to.Prompt+"|"+strings.Join(strings.Fields(to.Context), " "))
	return nil
}

type world struct {
	t     *testing.T
	dir   string
	store *orch.Store
	reg   *agent.Registry
	tr    *Tracker
	sent  []any
	mu    sync.Mutex
}

// newWorld is a repo on main with a committed and b, and a tracker over a store of its own.
func newWorld(t *testing.T) *world {
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	sh(t, dir, "init", "-q", "-b", "main")
	write(t, dir, "a", "a1\n")
	write(t, dir, "b", "b1\n")
	sh(t, dir, "add", ".")
	sh(t, dir, "commit", "-qm", "init")
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	w := &world{t: t, dir: dir, store: store, reg: agent.NewRegistry(hub.New())}
	w.tr = &Tracker{Git: checkpoint.Git{Env: isolated}, Store: store, Registry: w.reg, Publish: func(m any) {
		w.mu.Lock()
		defer w.mu.Unlock()
		w.sent = append(w.sent, m)
	}}
	return w
}

func (w *world) chat(id string) (*agent.Agent, *driver) {
	d := &driver{}
	a := w.reg.Add(id, w.dir, "claude", d)
	a.SetChatOnly(true)
	d.stop = func() { a.TurnEnded(false); w.tr.End(context.Background(), id) }
	return a, d
}

// turn sends prompt to a, whose turn runs work on the tree, and returns its user item's seq.
func (w *world) turn(a *agent.Agent, d *driver, prompt string, work func()) int64 {
	w.t.Helper()
	w.tr.Start(context.Background(), a)
	a.Record(timeline.Event{Kind: "user", Text: prompt})
	_, seq := a.Timeline.State()
	a.Working()
	work()
	a.Record(timeline.Event{Kind: "assistant_text", Text: "done: " + prompt})
	a.Record(timeline.Event{Kind: "result", OK: true})
	a.TurnEnded(false)
	w.tr.End(context.Background(), a.ID())
	d.mu.Lock()
	d.point = "after " + prompt
	d.mu.Unlock()
	return seq
}

func refs(t *testing.T, dir string) []string {
	out := sh(t, dir, "for-each-ref", "--format=%(refname)", checkpoint.Prefix)
	if out == "" {
		return nil
	}
	return strings.Split(out, "\n")
}

func TestATurnIsRecordedWithTheFilesItChanged(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	seq := w.turn(a, d, "edit a", func() {
		write(t, w.dir, "a", "a1\na2\n")
		write(t, w.dir, "new/c", "c\n")
	})
	turns, err := w.tr.List("s1")
	if err != nil || len(turns) != 1 {
		t.Fatalf("%v %+v", err, turns)
	}
	got := turns[0]
	if got.ItemSeq != seq || got.Files != 2 || got.Added != 2 || got.Removed != 0 || got.Status != orch.CheckpointCaptured || got.Start == "" || got.End == "" {
		t.Fatalf("%+v", got)
	}
	if r := refs(t, w.dir); !slices.Equal(r, []string{checkpoint.Ref("s1", seq, true), checkpoint.Ref("s1", seq, false)}) {
		t.Fatalf("refs %v", r)
	}
	if len(w.sent) != 1 || w.sent[0].(proto.CheckpointUpdate).Turn.ItemSeq != seq {
		t.Fatalf("published %+v", w.sent)
	}
	if st := sh(t, w.dir, "status", "--porcelain"); st != "M a\n?? new/" && st != " M a\n?? new/" {
		t.Fatalf("the capture changed the user's state:\n%s", st)
	}
}

func TestAPromptThatMadeNoUserItemIsNotRecorded(t *testing.T) {
	w := newWorld(t)
	a, _ := w.chat("s1")
	defer func(was time.Duration) { BindWait = was }(BindWait)
	BindWait = 100 * time.Millisecond
	w.tr.Start(context.Background(), a)
	a.Working()
	a.TurnEnded(false)
	w.tr.End(context.Background(), "s1")
	for w.tr.capturing("s1") {
		time.Sleep(10 * time.Millisecond)
	}
	if turns, _ := w.tr.List("s1"); len(turns) != 0 {
		t.Fatalf("%+v", turns)
	}
	if r := refs(t, w.dir); len(r) != 0 {
		t.Fatalf("left refs %v", r)
	}
}

func TestAChatOutsideARepositoryIsNotTracked(t *testing.T) {
	w := newWorld(t)
	d := &driver{}
	a := w.reg.Add("s1", t.TempDir(), "claude", d)
	a.SetChatOnly(true)
	w.tr.Start(context.Background(), a)
	if w.tr.capturing("s1") {
		t.Fatal("a folder with no repository got a checkpoint")
	}
}

func TestRewindingPutsBackTheFilesOfThatTurnOnAndCutsTheConversation(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	second := w.turn(a, d, "second", func() {
		write(t, w.dir, "a", "a1\nfirst\nsecond\n")
		write(t, w.dir, "made/c", "c\n")
		os.Remove(filepath.Join(w.dir, "b"))
	})
	w.turn(a, d, "third", func() { write(t, w.dir, "a", "a1\nfirst\nsecond\nthird\n") })
	write(t, w.dir, "mine", "the user's own file\n")

	done, err := w.tr.Rewind(context.Background(), "s1", second, true)
	if err != nil {
		t.Fatal(err)
	}
	if done.Prompt != "second" {
		t.Fatalf("prompt %q", done.Prompt)
	}
	slices.Sort(done.Restored)
	if !slices.Equal(done.Restored, []string{"a", "b"}) || !slices.Equal(done.Removed, []string{"made/c"}) {
		t.Fatalf("%+v", done)
	}
	if read(w.dir, "a") != "a1\nfirst\n" || read(w.dir, "b") != "b1\n" || read(w.dir, "made/c") != "<missing>" {
		t.Fatalf("a=%q b=%q c=%q", read(w.dir, "a"), read(w.dir, "b"), read(w.dir, "made/c"))
	}
	if _, err := os.Stat(filepath.Join(w.dir, "made")); !os.IsNotExist(err) {
		t.Fatal("the folder the turn made stayed")
	}
	if read(w.dir, "mine") != "the user's own file\n" {
		t.Fatal("a file no turn touched changed")
	}
	if len(d.rewind) != 1 || !strings.HasPrefix(d.rewind[0], "after first|second|") || !strings.Contains(d.rewind[0], "first") {
		t.Fatalf("driver got %q", d.rewind)
	}
	if items, _ := a.Timeline.Page(0, 1000); len(items) == 0 || items[len(items)-1].Seq >= second {
		t.Fatalf("the timeline still holds the cut items: %+v", items)
	}
	if turns, _ := w.tr.List("s1"); len(turns) != 1 || turns[0].Files != 1 {
		t.Fatalf("turns left %+v", turns)
	}
	if r := refs(t, w.dir); len(r) != 2 {
		t.Fatalf("refs left %v", r)
	}
}

func TestRewindingTheChatOnlyLeavesTheFilesBe(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	seq := w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	done, err := w.tr.Rewind(context.Background(), "s1", seq, false)
	if err != nil {
		t.Fatal(err)
	}
	if len(done.Restored)+len(done.Removed) != 0 || read(w.dir, "a") != "a1\nfirst\n" {
		t.Fatalf("%+v a=%q", done, read(w.dir, "a"))
	}
	if len(d.rewind) != 1 || !strings.HasPrefix(d.rewind[0], "|first|") {
		t.Fatalf("driver got %q", d.rewind)
	}
}

func TestAConversationThatCantGoBackLeavesTheFilesAsTheyWere(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	seq := w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	d.fail = errors.New("no such message")
	_, err := w.tr.Rewind(context.Background(), "s1", seq, true)
	var f *Failure
	if !errors.As(err, &f) || !strings.Contains(f.Message, "no such message") {
		t.Fatalf("%v", err)
	}
	if read(w.dir, "a") != "a1\nfirst\n" {
		t.Fatalf("a=%q", read(w.dir, "a"))
	}
	if _, ok := a.Timeline.Item(seq); !ok {
		t.Fatal("the timeline was cut")
	}
	if turns, _ := w.tr.List("s1"); len(turns) != 1 {
		t.Fatalf("turns %+v", turns)
	}
}

func TestThePreviewNamesWhatTheUserAndOtherChatsChangedSince(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	other, od := w.chat("s2")
	seq := w.turn(a, d, "first", func() {
		write(t, w.dir, "a", "a1\nfirst\n")
		write(t, w.dir, "b", "b1\nfirst\n")
	})
	w.turn(other, od, "theirs", func() { write(t, w.dir, "b", "b1\nfirst\ntheirs\n") })
	write(t, w.dir, "a", "a1\nfirst\nby hand\n")
	pv, err := w.tr.Preview(context.Background(), "s1", seq)
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(pv.Paths, []string{"a", "b"}) || !slices.Equal(pv.Edited, []string{"a", "b"}) || !slices.Equal(pv.Others, []string{"b"}) {
		t.Fatalf("%+v", pv)
	}
	if !pv.Files || pv.Commits != 0 || pv.AgentID != "s1" || pv.Type != "checkpoint.preview" {
		t.Fatalf("%+v", pv)
	}
}

func TestFilesDontGoBackAcrossABranchSwitch(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	seq := w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	sh(t, w.dir, "switch", "-q", "-c", "other")
	pv, err := w.tr.Preview(context.Background(), "s1", seq)
	if err != nil {
		t.Fatal(err)
	}
	if pv.Files || !strings.Contains(pv.Reason, "main to other") {
		t.Fatalf("%+v", pv)
	}
	if _, err := w.tr.Rewind(context.Background(), "s1", seq, true); err == nil {
		t.Fatal("the files went back on another branch")
	}
	if read(w.dir, "a") != "a1\nfirst\n" {
		t.Fatal("the refused rewind changed a")
	}
	if _, err := w.tr.Rewind(context.Background(), "s1", seq, false); err != nil {
		t.Fatalf("the chat alone can still go back: %v", err)
	}
}

func TestATurnUnderWayIsStoppedAndItsEndCapturedBeforeTheRewind(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	first := w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	w.tr.Start(context.Background(), a)
	a.Record(timeline.Event{Kind: "user", Text: "second"})
	a.Working()
	write(t, w.dir, "b", "b1\nhalf done\n")
	done, err := w.tr.Rewind(context.Background(), "s1", first, true)
	if err != nil {
		t.Fatal(err)
	}
	if a.Turn() == "working" {
		t.Fatal("the turn is still under way")
	}
	slices.Sort(done.Restored)
	if !slices.Equal(done.Restored, []string{"a", "b"}) || read(w.dir, "b") != "b1\n" {
		t.Fatalf("%+v b=%q", done, read(w.dir, "b"))
	}
	if turns, _ := w.tr.List("s1"); len(turns) != 0 {
		t.Fatalf("a capture landed after the rewind: %+v", turns)
	}
}

func TestPruneDropsTheRefsOfSessionsTheStoreForgot(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	w.turn(a, d, "first", func() { write(t, w.dir, "a", "a1\nfirst\n") })
	if err := w.tr.Prune(context.Background()); err != nil {
		t.Fatal(err)
	}
	if r := refs(t, w.dir); len(r) != 0 {
		t.Fatalf("refs %v", r)
	}
	if turns, _ := w.tr.List("s1"); len(turns) != 0 {
		t.Fatalf("%+v", turns)
	}
}

// upstream is a branch from main, in a worktree of its own, with a commit made before the test that writes b and adds
// c: what origin/main holds that the chat's branch doesn't.
func (w *world) upstream() {
	w.t.Helper()
	wt := filepath.Join(w.t.TempDir(), "upstream")
	sh(w.t, w.dir, "worktree", "add", "-q", "-b", "upstream", wt, "main")
	write(w.t, wt, "b", "b1\nfrom upstream\n")
	write(w.t, wt, "c", "c\n")
	sh(w.t, wt, "add", ".")
	sh(w.t, wt, "commit", "-q", "--date=2026-01-01T00:00:00", "-m", "from elsewhere")
}

func TestATurnThatSwitchesToNewerCommitsCountsOnlyWhatItChanged(t *testing.T) {
	w := newWorld(t)
	w.upstream()
	a, d := w.chat("s1")
	write(t, w.dir, "notes", "uncommitted before the turn\n")
	w.turn(a, d, "switch and edit", func() {
		sh(t, w.dir, "switch", "-q", "-c", "test", "--no-track", "upstream")
		write(t, w.dir, "a", "a1\na2\n")
	})
	turns, err := w.tr.List("s1")
	if err != nil || len(turns) != 1 {
		t.Fatalf("%v %+v", err, turns)
	}
	got := turns[0]
	if got.Files != 1 || got.Added != 1 || got.Removed != 0 {
		t.Fatalf("the turn counts the commits it switched to: %+v", got)
	}
	if names := sh(t, w.dir, "diff", "--name-only", got.Start, got.End); names != "a" {
		t.Fatalf("the Turns diff reads %q", names)
	}
}

func TestATurnThatPullsKeepsItsOwnCommitsAndRewindsOnlyThem(t *testing.T) {
	w := newWorld(t)
	w.upstream()
	a, d := w.chat("s1")
	seq := w.turn(a, d, "commit, pull, edit", func() {
		write(t, w.dir, "own", "own\n")
		sh(t, w.dir, "add", "own")
		sh(t, w.dir, "commit", "-qm", "made in the turn")
		sh(t, w.dir, "merge", "-q", "--no-edit", "upstream")
		write(t, w.dir, "a", "a1\na2\n")
	})
	turns, _ := w.tr.List("s1")
	if len(turns) != 1 || turns[0].Files != 2 {
		t.Fatalf("%+v", turns)
	}
	pv, err := w.tr.Preview(context.Background(), "s1", seq)
	if err != nil {
		t.Fatal(err)
	}
	if !pv.Files || !slices.Equal(pv.Paths, []string{"a", "own"}) || pv.Commits != 2 {
		t.Fatalf("%+v", pv)
	}
	if _, err := w.tr.Rewind(context.Background(), "s1", seq, true); err != nil {
		t.Fatal(err)
	}
	if read(w.dir, "a") != "a1\n" || read(w.dir, "own") != "<missing>" || read(w.dir, "b") != "b1\nfrom upstream\n" || read(w.dir, "c") != "c\n" {
		t.Fatalf("a=%q own=%q b=%q c=%q", read(w.dir, "a"), read(w.dir, "own"), read(w.dir, "b"), read(w.dir, "c"))
	}
}

func TestRewindCarriesOnlyTheLatestProviderSegmentAndNoSharedTitle(t *testing.T) {
	w := newWorld(t)
	a, d := w.chat("s1")
	a.SetTitle("private title")
	a.Record(timeline.Event{Kind: "user", Text: "private prompt"})
	for _, text := range []string{"previous provider", "current prompt"} {
		a.Record(timeline.Event{Kind: "user", Text: text, ContextChange: &proto.ContextChange{Edited: true}})
	}
	seq := w.turn(a, d, "drop this", func() {})
	if _, err := w.tr.Rewind(t.Context(), "s1", seq, false); err != nil {
		t.Fatal(err)
	}
	if len(d.rewind) != 1 || !strings.Contains(d.rewind[0], "User: current prompt") || strings.Contains(d.rewind[0], "private") || strings.Contains(d.rewind[0], "previous provider") {
		t.Fatalf("context passed to the driver: %q", d.rewind)
	}
}
