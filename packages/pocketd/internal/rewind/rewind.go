// Package rewind keeps a chat's turns as checkpoints, so the app can show what one turn changed, and takes a chat
// back to before one of its prompts: its conversation, and its files if asked.
//
// A turn's start is captured before its prompt reaches the agent, its end when the turn ends. Only the user's own
// prompts to a chat on this machine are tracked: a message sent mid-turn joins the turn under way, and a host's
// sessions are tracked by the host's pocketd.
package rewind

import (
	"context"
	"fmt"
	"log"
	"math"
	"slices"
	"strconv"
	"sync"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/checkpoint"
	"pocketd/internal/hosts"
	"pocketd/internal/mcp"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// CaptureWait bounds a start capture: past it, the prompt goes out and its turn has no checkpoints.
const CaptureWait = 3 * time.Second

// EndWait bounds an end capture.
const EndWait = 10 * time.Second

// carryWait bounds carrying a turn's start, within EndWait, leaving the rest to store the start as captured.
const carryWait = EndWait / 2

// StopWait is how long a rewind waits for a turn it stopped to end.
const StopWait = 5 * time.Second

// Tracker keeps the checkpoints of every chat on this machine.
type Tracker struct {
	Git      checkpoint.Git
	Store    *orch.Store
	Registry *agent.Registry
	// Publish sends a message to every client; nil sends nothing.
	Publish func(msg any)
	Now     func() time.Time
	// Stop ends session's turn under way; nil interrupts its driver.
	Stop func(session string) error

	mu      sync.Mutex
	pending map[string]started
	// ending are the sessions whose end capture runs.
	ending map[string]bool
	// rewinding are the sessions a rewind takes back now.
	rewinding map[string]bool
	// early counts the turn ends a next prompt captured before the turn change came: End skips that many.
	early map[string]int
}

// started is a turn whose start is captured and whose end isn't yet.
type started struct {
	snap checkpoint.Snapshot
	// ref keeps snap from git's gc until the turn's own refs do.
	ref    string
	top    string
	gitDir string
	// after is the timeline's newest seq before the prompt: the prompt's user item comes after it.
	after int64
	point string
	at    int64
	// starts is the agent's count of turns begun before the prompt went out.
	starts int
}

func (t *Tracker) now() time.Time {
	if t.Now != nil {
		return t.Now()
	}
	return time.Now()
}

// pendingRef is the folder of refs, start and end, that hold a turn's captures until its prompt's user item names
// the turn. Each start has its own, so a turn's end deleting its own never takes the next one's.
func pendingRef(session string, at int64) string {
	return checkpoint.SessionPrefix(session) + "pending/" + strconv.FormatInt(at, 10) + "/"
}

// Tracked is whether a's prompts are checkpointed: a chat this pocketd runs.
func Tracked(a *agent.Agent) bool {
	s := a.Summary()
	return s.ChatOnly && !hosts.Tagged(s.ID) && s.Cwd != ""
}

func idle(turn string) bool { return turn == "idle" || turn == "done" }

// Start captures the work tree a's next prompt finds, before it goes out. A prompt sent mid-turn joins the turn
// under way, which has its start already.
func (t *Tracker) Start(ctx context.Context, a *agent.Agent) {
	if t == nil || !Tracked(a) || !idle(a.Turn()) {
		return
	}
	s := a.Summary()
	// A prompt sent before its chat's last turn change came: that turn's end is the tree as it stands now.
	t.mu.Lock()
	last, open := t.pending[s.ID]
	turned := open && a.Starts() > last.starts
	if turned {
		delete(t.pending, s.ID)
		if t.early == nil {
			t.early = map[string]int{}
		}
		t.early[s.ID]++
		t.markEnding(s.ID)
	}
	t.mu.Unlock()
	if turned {
		t.finish(ctx, s.ID, last)
	}
	ctx, cancel := context.WithTimeout(ctx, CaptureWait)
	defer cancel()
	top, err := t.Git.Top(ctx, s.Cwd)
	if err != nil {
		return // not a repository
	}
	gitDir, err := t.Git.GitDir(ctx, top)
	if err != nil {
		return
	}
	point := ""
	if r, ok := a.Driver().(agent.Rewinder); ok {
		point = r.Point()
	}
	_, after := a.Timeline.State()
	began := t.now()
	ref := pendingRef(s.ID, began.UnixNano())
	snap, err := t.Git.Capture(ctx, top, ref+"start", "Zoes checkpoint: before a prompt")
	if err != nil {
		log.Printf("checkpoint: start of %.8s: %v", s.ID, err)
		return
	}
	if took := t.now().Sub(began); took > time.Second {
		log.Printf("checkpoint: start of %.8s took %v", s.ID, took)
	}
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.pending == nil {
		t.pending = map[string]started{}
	}
	if old, ok := t.pending[s.ID]; ok {
		t.Git.Delete(context.WithoutCancel(ctx), old.top, old.ref) // a prompt whose turn never ended, as a command's
	}
	t.pending[s.ID] = started{snap: snap, ref: ref, top: top, gitDir: gitDir, after: after, point: point, at: t.now().UnixMilli(), starts: a.Starts()}
}

// Forget drops the start of session's prompt that didn't go out.
func (t *Tracker) Forget(session string) {
	if t == nil {
		return
	}
	t.mu.Lock()
	p, ok := t.pending[session]
	delete(t.pending, session)
	t.mu.Unlock()
	if ok {
		t.Git.Delete(context.Background(), p.top, p.ref)
	}
}

// End captures the work tree session's turn left, before the next prompt can change it, and records the turn under
// the user item its prompt made. A chat that shows its prompt from a transcript may show it after the turn ends:
// the turn is recorded once it does, within BindWait.
func (t *Tracker) End(ctx context.Context, session string) {
	if t == nil {
		return
	}
	t.mu.Lock()
	if t.early[session] > 0 {
		t.early[session]--
		t.mu.Unlock()
		return
	}
	p, ok := t.pending[session]
	delete(t.pending, session)
	if ok {
		t.markEnding(session)
	}
	t.mu.Unlock()
	if ok {
		t.finish(ctx, session, p)
	}
}

// markEnding notes that session's end capture runs; under mu.
func (t *Tracker) markEnding(session string) {
	if t.ending == nil {
		t.ending = map[string]bool{}
	}
	t.ending[session] = true
}

// finish captures the end of the turn p began and records it.
func (t *Tracker) finish(ctx context.Context, session string, p started) {
	ctx, cancel := context.WithTimeout(ctx, EndWait)
	end, err := t.Git.Capture(ctx, p.top, p.ref+"end", "Zoes checkpoint: after a turn")
	cancel()
	if err != nil {
		log.Printf("checkpoint: end of %.8s: %v", session, err)
	}
	a, _ := t.Registry.Get(session)
	if a == nil {
		t.ended(session, p)
		return
	}
	if prompt, ok := promptAfter(a, p.after); ok {
		t.record(session, p, end, err == nil, prompt)
		return
	}
	go func() {
		deadline := time.Now().Add(BindWait)
		for time.Now().Before(deadline) {
			time.Sleep(50 * time.Millisecond)
			if prompt, ok := promptAfter(a, p.after); ok {
				t.record(session, p, end, err == nil, prompt)
				return
			}
		}
		t.ended(session, p) // a command with no prompt of the user's, as /compact
	}()
}

// BindWait is how long a turn's end waits for its prompt to show.
var BindWait = 5 * time.Second

// ended forgets the turn p began, whose end is recorded or never will be.
func (t *Tracker) ended(session string, p started) {
	t.Git.Delete(context.Background(), p.top, p.ref)
	t.mu.Lock()
	delete(t.ending, session)
	t.mu.Unlock()
}

// record keeps the turn p began, under its prompt's user item, with its end when captured.
func (t *Tracker) record(session string, p started, end checkpoint.Snapshot, captured bool, prompt proto.Item) {
	defer t.ended(session, p)
	ctx, cancel := context.WithTimeout(context.Background(), EndWait)
	defer cancel()
	start, head := p.snap.Commit, p.snap.Head
	if captured {
		start, head = t.carried(ctx, session, p, end)
	}
	if err := t.Git.SetRef(ctx, p.top, checkpoint.Ref(session, prompt.Seq, false), start); err != nil {
		log.Printf("checkpoint: start ref of %.8s: %v", session, err)
		return
	}
	c := orch.Checkpoint{Session: session, ItemSeq: prompt.Seq, Top: p.top, GitDir: p.gitDir, Start: start, Head: head,
		Branch: p.snap.Branch, Point: p.point, Skipped: p.snap.Skipped, Status: orch.CheckpointPartial, At: p.at}
	if captured {
		if err := t.Git.SetRef(ctx, p.top, checkpoint.Ref(session, prompt.Seq, true), end.Commit); err != nil {
			log.Printf("checkpoint: end ref of %.8s: %v", session, err)
		} else if changes, err := t.Git.Changes(ctx, p.top, start, end.Commit); err == nil {
			c.End, c.Status = end.Commit, orch.CheckpointCaptured
			c.Skipped = union(c.Skipped, end.Skipped)
			for _, ch := range changes {
				c.Paths = append(c.Paths, ch.Path)
				c.Added += ch.Added
				c.Removed += ch.Removed
			}
			c.Files = len(changes)
		}
	}
	dropped, err := t.Store.PutCheckpoint(c)
	if err != nil {
		log.Printf("checkpoint: record %.8s: %v", session, err)
		return
	}
	t.deleteRefs(ctx, dropped)
	if t.Publish != nil {
		t.Publish(proto.NewCheckpointUpdate(session, wire(c)))
	}
}

// carried is the start of the turn p began, and the HEAD under it, as they would read had the commits HEAD came to
// stand on from elsewhere during the turn been there before it: a pull, a branch switch or a rebase. Their changes
// are then no part of what the turn changed, for its count, its diff and a rewind alike; the commits the agent made
// in the turn stay part of it. The start as captured when nothing came from elsewhere, or when it conflicts with what
// came.
func (t *Tracker) carried(ctx context.Context, session string, p started, end checkpoint.Snapshot) (start, head string) {
	ctx, cancel := context.WithTimeout(ctx, carryWait)
	defer cancel()
	carried, err := t.Git.Carry(ctx, p.top, p.snap, end.Head, time.UnixMilli(p.at))
	if err != nil {
		log.Printf("checkpoint: the start of %.8s stays as captured: %v", session, err)
		return p.snap.Commit, p.snap.Head
	}
	return carried.Commit, carried.Head
}

// promptAfter is the first prompt of the user's that a's timeline shows after seq.
func promptAfter(a *agent.Agent, seq int64) (proto.Item, bool) {
	items, _ := a.Timeline.Page(seq, math.MaxInt)
	for _, it := range items {
		if it.Kind == "user" && it.Origin == "" {
			return it, true
		}
	}
	return proto.Item{}, false
}

func union(a, b []string) []string {
	out := slices.Clone(a)
	for _, s := range b {
		if !slices.Contains(out, s) {
			out = append(out, s)
		}
	}
	return out
}

func wire(c orch.Checkpoint) proto.Turn {
	return proto.Turn{ItemSeq: c.ItemSeq, Top: c.Top, Start: c.Start, End: c.End, Files: c.Files, Added: c.Added, Removed: c.Removed,
		Status: c.Status, At: c.At}
}

func (t *Tracker) deleteRefs(ctx context.Context, cs []orch.Checkpoint) {
	for _, c := range cs {
		for _, end := range []bool{false, true} {
			ref := checkpoint.Ref(c.Session, c.ItemSeq, end)
			if err := t.Git.Delete(ctx, c.GitDir, ref); err != nil {
				log.Printf("checkpoint: delete %s: %v", ref, err)
			}
		}
	}
}

// List is session's turns, oldest first.
func (t *Tracker) List(session string) ([]proto.Turn, error) {
	cs, err := t.Store.Checkpoints(session)
	if err != nil {
		return nil, err
	}
	out := make([]proto.Turn, 0, len(cs))
	for _, c := range cs {
		out = append(out, wire(c))
	}
	return out, nil
}

// Prune deletes the refs of sessions the store no longer holds, then their rows.
func (t *Tracker) Prune(ctx context.Context) error {
	orphans, err := t.Store.OrphanCheckpoints()
	if err != nil || len(orphans) == 0 {
		return err
	}
	var sessions []string
	for _, c := range orphans {
		if !slices.Contains(sessions, c.Session) {
			sessions = append(sessions, c.Session)
			if err := t.Git.Delete(ctx, c.GitDir, checkpoint.SessionPrefix(c.Session)); err != nil {
				log.Printf("checkpoint: prune %.8s: %v", c.Session, err)
			}
		}
	}
	return t.Store.ForgetCheckpoints(sessions)
}

// Failure is a rewind refused, in words for the user.
type Failure struct{ Message string }

func (f *Failure) Error() string { return f.Message }

func refuse(format string, args ...any) error { return &Failure{Message: fmt.Sprintf(format, args...)} }

// plan is what a rewind of session to before the prompt at seq does to files.
type plan struct {
	target  orch.Checkpoint
	paths   []string
	preview proto.CheckpointPreview
	// now is the work tree as the plan found it; a rewind of files can go back to it.
	now checkpoint.Snapshot
}

func (t *Tracker) plan(ctx context.Context, session string, seq int64) (plan, error) {
	// A native point belongs to its own provider. Applying another
	// provider's point (especially an empty one) could erase the wrong chat.
	if t.Registry != nil {
		if a, err := t.Registry.Get(session); err == nil && a.Timeline.CrossesHandoff(seq) {
			return plan{}, refuse("Cannot rewind across a provider handoff")
		}
	}
	cs, err := t.Store.Checkpoints(session)
	if err != nil {
		return plan{}, err
	}
	i := slices.IndexFunc(cs, func(c orch.Checkpoint) bool { return c.ItemSeq == seq })
	if i < 0 {
		return plan{}, refuse("This message has no checkpoint to go back to")
	}
	target, later := cs[i], cs[i:]
	nowRef := checkpoint.SessionPrefix(session) + "now"
	now, err := t.Git.Capture(ctx, target.Top, nowRef, "Zoes checkpoint: before a rewind")
	if err == nil {
		// The commit outlives its ref for as long as a rewind needs it: git keeps fresh objects two weeks.
		t.Git.Delete(context.WithoutCancel(ctx), target.Top, nowRef)
	} else {
		return plan{}, refuse("Couldn't read the files in %s: %v", target.Top, err)
	}
	p := plan{target: target, now: now}
	pv := &p.preview
	// Each turn's own paths, and for a turn whose end is missing, all it may have changed: up to the next start.
	wrote := map[string]string{} // path → the commit holding what this session last wrote there
	for j, c := range later {
		paths, last := c.Paths, c.End
		if c.End == "" {
			upTo := now.Commit
			if j+1 < len(later) {
				upTo = later[j+1].Start
			}
			changes, err := t.Git.Changes(ctx, c.Top, c.Start, upTo)
			if err != nil {
				return plan{}, err
			}
			paths, last = nil, upTo
			for _, ch := range changes {
				paths = append(paths, ch.Path)
			}
		}
		for _, path := range paths {
			if !slices.Contains(p.paths, path) {
				p.paths = append(p.paths, path)
			}
			wrote[path] = last
		}
		pv.Skipped = union(pv.Skipped, c.Skipped)
	}
	// A file kept out of some capture for its size reads as added or removed there; it stays as it is.
	pv.Skipped = union(pv.Skipped, now.Skipped)
	p.paths = slices.DeleteFunc(p.paths, func(path string) bool { return slices.Contains(pv.Skipped, path) })
	byCommit := map[string][]string{}
	for _, path := range p.paths {
		byCommit[wrote[path]] = append(byCommit[wrote[path]], path)
	}
	for commit, paths := range byCommit {
		same, err := t.Git.Same(ctx, target.Top, commit, paths)
		if err != nil {
			return plan{}, err
		}
		for _, path := range paths {
			if !same[path] {
				pv.Edited = append(pv.Edited, path)
			}
		}
	}
	pv.Others = t.others(session, target, p.paths)
	pv.Paths, pv.ItemSeq, pv.Commits = p.paths, seq, t.Git.CommitsSince(ctx, target.Top, target.Head)
	pv.Files = true
	if branch := t.Git.Branch(ctx, target.Top); branch != target.Branch {
		pv.Files = false
		pv.Reason = fmt.Sprintf("The branch changed from %s to %s since this message", branchName(target.Branch), branchName(branch))
	}
	slices.Sort(pv.Paths)
	slices.Sort(pv.Edited)
	return p, nil
}

func branchName(branch string) string {
	if branch == "" {
		return "a detached HEAD"
	}
	return branch
}

// others are the paths, of paths, that another session's turns in the same checkout changed since target began.
func (t *Tracker) others(session string, target orch.Checkpoint, paths []string) []string {
	var out []string
	cs, err := t.Store.CheckpointsIn(target.Top)
	if err != nil {
		return out
	}
	for _, c := range cs {
		if c.Session == session || c.At < target.At {
			continue
		}
		for _, path := range c.Paths {
			if slices.Contains(paths, path) && !slices.Contains(out, path) {
				out = append(out, path)
			}
		}
	}
	slices.Sort(out)
	return out
}

// Preview is what a rewind of session to before the prompt at seq would do.
func (t *Tracker) Preview(ctx context.Context, session string, seq int64) (proto.CheckpointPreview, error) {
	p, err := t.plan(ctx, session, seq)
	if err != nil {
		return proto.CheckpointPreview{}, err
	}
	pv := p.preview
	pv.Type, pv.AgentID = "checkpoint.preview", session
	pv.Paths, pv.Edited, pv.Others, pv.Skipped = nonNil(pv.Paths), nonNil(pv.Edited), nonNil(pv.Others), nonNil(pv.Skipped)
	return pv, nil
}

func nonNil(s []string) []string {
	if s == nil {
		return []string{}
	}
	return s
}

// Rewound is what a rewind did.
type Rewound struct {
	// Prompt is the text of the prompt the rewind took back.
	Prompt   string
	Restored []string
	Removed  []string
}

// Rewind takes session back to before the prompt at seq: its conversation, and with files, every file its turns
// changed from that prompt on. A turn under way is stopped first. When the conversation can't go back, the files
// are put back as they were.
func (t *Tracker) Rewind(ctx context.Context, session string, seq int64, files bool) (Rewound, error) {
	a, err := t.Registry.Get(session)
	if err != nil {
		return Rewound{}, refuse("That session isn't running")
	}
	r, ok := a.Driver().(agent.Rewinder)
	if !ok || !Tracked(a) {
		return Rewound{}, refuse("This session can't go back in its conversation")
	}
	prompt, ok := a.Timeline.Item(seq)
	if !ok || prompt.Kind != "user" {
		return Rewound{}, refuse("That message isn't in the conversation")
	}
	t.mu.Lock()
	if t.rewinding[session] {
		t.mu.Unlock()
		return Rewound{}, refuse("This chat is already going back")
	}
	if t.rewinding == nil {
		t.rewinding = map[string]bool{}
	}
	t.rewinding[session] = true
	t.mu.Unlock()
	defer func() {
		t.mu.Lock()
		delete(t.rewinding, session)
		t.mu.Unlock()
	}()
	if err := t.stop(ctx, a); err != nil {
		return Rewound{}, err
	}
	p, err := t.plan(ctx, session, seq)
	if err != nil {
		return Rewound{}, err
	}
	var done Rewound
	if files {
		if !p.preview.Files {
			return Rewound{}, refuse("%s", p.preview.Reason)
		}
		put, err := t.Git.Restore(ctx, p.target.Top, p.target.Start, p.paths, p.now.Commit)
		if err != nil {
			return Rewound{}, refuse("Couldn't put the files back: %v", err)
		}
		done.Restored, done.Removed = put.Written, put.Removed
	}
	items, _ := a.Timeline.Page(0, math.MaxInt)
	kept := slices.DeleteFunc(items, func(it proto.Item) bool { return it.Seq >= seq })
	to := agent.RewindTo{Prompt: prompt.Text, Kept: prompts(kept)}
	if len(kept) > 0 {
		// ACP rebuilds a fresh session. The shared title and earlier turns
		// may contain history the user omitted or edited at the last handoff.
		title := a.Summary().Title
		for i := len(kept) - 1; i >= 0; i-- {
			if kept[i].ContextChange != nil {
				title, kept = "Current conversation", kept[i:]
				break
			}
		}
		to.Context = mcp.ContextBlock(title, kept, 0)
	}
	// A driver that opens a new provider session reports its id before Rewind returns.
	a.KeepTimeline(true)
	err = r.Rewind(p.target.Point, to)
	a.KeepTimeline(false)
	if err != nil {
		if files {
			if _, undo := t.Git.Restore(context.WithoutCancel(ctx), p.target.Top, p.now.Commit, p.paths, ""); undo != nil {
				log.Printf("checkpoint: undo files of %.8s: %v", session, undo)
			}
		}
		return Rewound{}, refuse("Couldn't take the conversation back: %v", err)
	}
	a.CutTimeline(seq)
	if err := t.Store.CutItems(session, seq); err != nil {
		log.Printf("checkpoint: cut items of %.8s: %v", session, err)
	}
	dropped, err := t.Store.DropCheckpoints(session, seq)
	if err != nil {
		log.Printf("checkpoint: drop turns of %.8s: %v", session, err)
	}
	t.deleteRefs(ctx, dropped)
	// Every client drops the turns gone, not only the one that asked.
	if turns, err := t.List(session); err == nil && t.Publish != nil {
		t.Publish(proto.NewCheckpointList("", session, turns))
	}
	done.Prompt = prompt.Text
	return done, nil
}

// prompts counts the user's own prompts among items.
func prompts(items []proto.Item) int {
	n := 0
	for _, it := range items {
		if it.Kind == "user" && it.ParentToolUseID == "" {
			n++
		}
	}
	return n
}

// stop ends a's turn under way, if one is, and waits for it to end and for its end to be captured, so no capture
// lands after the rewind.
func (t *Tracker) stop(ctx context.Context, a *agent.Agent) error {
	if !idle(a.Turn()) {
		var err error
		if t.Stop != nil {
			err = t.Stop(a.ID())
		} else {
			err = a.Driver().Interrupt()
		}
		if err != nil {
			return refuse("Couldn't stop the turn under way: %v", err)
		}
	}
	deadline := time.After(StopWait + EndWait)
	for !idle(a.Turn()) || t.capturing(a.ID()) {
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-deadline:
			if !idle(a.Turn()) {
				return refuse("The turn under way didn't stop")
			}
			t.mu.Lock()
			delete(t.pending, a.ID()) // its end never came: the turn goes unrecorded
			t.mu.Unlock()
			return nil
		case <-time.After(50 * time.Millisecond):
		}
	}
	return nil
}

// capturing is whether session's turn has a start whose end isn't recorded yet.
func (t *Tracker) capturing(session string) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	_, pending := t.pending[session]
	return pending || t.ending[session]
}

// Item names a user item by its seq, as a client sends it.
func Item(seq int64) string { return "i" + strconv.FormatInt(seq, 10) }
