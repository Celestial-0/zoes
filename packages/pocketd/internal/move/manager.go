package move

import (
	"context"
	"crypto/rand"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"strings"
	"sync"
	"time"

	"pocketd/internal/hosts"
	"pocketd/internal/hub"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/ops"
	"pocketd/internal/proto"
)

type Source struct {
	Summary                                proto.AgentSummary
	Machine, Name, Project, Asked, Replied string
	Paths                                  []string
}
type Runtime interface {
	Source(context.Context, string) (Source, error)
	Checkpoint(context.Context, string) error
	Host(context.Context, string) (*Host, error)
	Name(string) (string, bool)
	Projects(context.Context, string) ([]string, error)
	Boat(string) bool
	Busy(context.Context, string) (bool, error)
	Interrupt(context.Context, string) error
	Open(context.Context, string, string, proto.LaunchSpec) (string, error)
	Configure(context.Context, string, proto.AgentSummary) error
	Close(context.Context, string) error
	Deliver(context.Context, string, string, string) error
	Untrack(context.Context, string, string) error
	Guard(context.Context, string, string, string) ([]proto.MoveHeld, error)
}
type held struct {
	ID, Text  string
	Delivered bool
}
type job struct {
	View                                      proto.SessionMove
	Source                                    Source
	Pack                                      *Pack
	Bundle                                    string
	Placed                                    *Placed
	Carried, Started, Fingerprint, Checkpoint string
	TargetBranch                              string
	// Files, Worktree and Into are what the move was asked for; Files is nil when it wasn't asked which.
	Files                      *[]string
	Worktree, Into             string
	Copy                       bool
	Attempt                    int
	Now, Interrupted           bool
	Guarded                    bool
	Prepared, ConversationDone bool
	Messages                   []held

	// Thread is set for a session in a Scratch folder, which lands in a new one on the destination; Worktree and Into don't apply.
	Thread bool
}
type Manager struct {
	mu      sync.Mutex
	db      *sql.DB
	runtime Runtime
	jobs    map[string]*job
	guards  map[string]*guard
	running map[string]bool
	feed    *hub.Hub
	ctx     context.Context
}

func Open(db *sql.DB, r Runtime) (*Manager, error) {
	m := &Manager{db: db, runtime: r, jobs: map[string]*job{}, guards: map[string]*guard{}, running: map[string]bool{}, feed: hub.New()}
	rows, err := db.Query(`SELECT saved FROM session_moves ORDER BY rowid`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var raw []byte
		var j job
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		if err := json.Unmarshal(raw, &j); err != nil {
			return nil, err
		}
		m.jobs[j.View.RequestID] = &j
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	rows.Close()
	rows, err = db.Query(`SELECT saved FROM session_move_guards`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var raw []byte
		var g guard
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		if err := json.Unmarshal(raw, &g); err != nil {
			return nil, err
		}
		m.guards[g.Agent] = &g
	}
	return m, rows.Err()
}
func (m *Manager) Run(ctx context.Context) {
	m.mu.Lock()
	m.ctx = ctx
	for _, g := range m.guards {
		if g.Mode == "release" {
			go func() {
				_, err := m.Guard(ctx, g.Agent, g.Request, "release")
				if err != nil {
					log.Printf("move release: %v", err)
				}
			}()
		}
	}
	for id, j := range m.jobs {
		if j.View.State != "moved" || hasUndelivered(j) {
			m.wakeLocked(id)
		}
	}
	m.mu.Unlock()
	<-ctx.Done()
}
func hasUndelivered(j *job) bool {
	for _, h := range j.Messages {
		if !h.Delivered {
			return true
		}
	}
	return false
}
func (m *Manager) Subscribe() (<-chan []byte, func()) { return m.feed.Subscribe() }
func (m *Manager) List() proto.SessionMoveList {
	m.mu.Lock()
	defer m.mu.Unlock()
	out := []proto.SessionMove{}
	for _, j := range m.jobs {
		if j.View.State != "cancelled" {
			out = append(out, view(j))
		}
	}
	return proto.NewSessionMoveList(out)
}
func view(j *job) proto.SessionMove {
	v := j.View
	v.Held = []proto.MoveHeld{}
	for _, h := range j.Messages {
		if !h.Delivered {
			v.Held = append(v.Held, proto.MoveHeld{ID: h.ID, Text: h.Text})
		}
	}
	return v
}
func (m *Manager) saveLocked(j *job) error {
	raw, err := json.Marshal(j)
	if err != nil {
		return err
	}
	_, err = m.db.Exec(`INSERT INTO session_moves(id,agent_id,state,saved) VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET state=excluded.state,saved=excluded.saved`, j.View.RequestID, j.View.AgentID, j.View.State, string(raw))
	if err == nil {
		m.feed.Publish(proto.NewSessionMoveUpdate(view(j)))
	}
	return err
}

// Options are what a move may be told: Files are the paths, relative to the project, to copy over, nil for the
// default ones; Worktree is where on the destination the new worktree goes; Into is where to clone a project the
// destination lacks, and Copy sends it from here rather than cloning it. The empty ones take the defaults.
type Options struct {
	Files          []string
	Worktree, Into string
	Copy           bool
}

func (o Options) valid() error {
	if o.Worktree != "" && !ValidPath(o.Worktree) || o.Into != "" && !ValidPath(o.Into) {
		return errors.New("invalid path")
	}
	for _, f := range o.Files {
		if _, ok := cleanRelative(f); !ok {
			return errors.New("invalid file path")
		}
	}
	return nil
}

func (m *Manager) Start(ctx context.Context, id, agent, machine, who, allowed string, now bool, ceiling ...string) error {
	return m.StartWith(ctx, id, agent, machine, who, allowed, now, Options{}, ceiling...)
}
func (m *Manager) StartWith(ctx context.Context, id, agent, machine, who, allowed string, now bool, opts Options, ceiling ...string) error {
	if err := opts.valid(); err != nil {
		return err
	}
	if !safeID(id) || len(id) > 64 {
		return errors.New("invalid move id")
	}
	m.mu.Lock()
	previous := m.jobs[id]
	if previous != nil {
		same := previous.View.AgentID == agent && previous.View.MachineID == machine
		m.mu.Unlock()
		if !same {
			return errors.New("move id was already used")
		}
		return nil
	}
	m.mu.Unlock()
	name, ok := m.runtime.Name(machine)
	if !ok {
		return errors.New("That machine isn't linked")
	}
	source, err := m.runtime.Source(ctx, agent)
	if err != nil {
		return err
	}
	if err = m.runtime.Checkpoint(ctx, agent); err != nil {
		return err
	}
	if len(ceiling) > 0 {
		source.Summary.Access = machinepolicy.Ceiling(ceiling[0], source.Summary.Access)
	}
	if source.Machine == machine {
		return errors.New("The session already runs there")
	}
	if !ValidPath(source.Summary.Cwd) || !ValidPath(source.Project) {
		return errors.New("invalid source path")
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if j := m.jobs[id]; j != nil {
		if j.View.AgentID != agent || j.View.MachineID != machine {
			return errors.New("move id was already used")
		}
		return nil
	}
	for _, j := range m.jobs {
		if j.View.AgentID == agent && j.View.State != "moved" && j.View.State != "cancelled" && j.View.State != "failed" {
			return errors.New("This session is already moving")
		}
	}
	j := &job{View: proto.SessionMove{RequestID: id, AgentID: agent, MachineID: machine, MachineName: name, SourceMachine: source.Machine, SourceName: source.Name, SourcePath: source.Summary.Cwd, Provider: source.Summary.Provider, State: "waiting", Step: "packing", SummaryOnly: source.Summary.Provider != "claude" && source.Summary.Provider != "codex", CanDelete: source.Summary.Cwd != source.Project, Held: []proto.MoveHeld{}, AskedBy: who, AllowedBy: allowed}, Source: source, Now: now, Checkpoint: "packing", Worktree: opts.Worktree, Into: opts.Into, Copy: opts.Copy}
	if opts.Files != nil {
		j.Files = &opts.Files
	}
	if err = m.saveLocked(j); err != nil {
		return err
	}
	m.jobs[id] = j
	log.Printf("session-move: id=%q asked_by=%q allowed_by=%q", id, who, allowed)
	m.wakeLocked(id)
	return nil
}
func (m *Manager) Change(id, action string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	j := m.jobs[id]
	if j == nil {
		return errors.New("Unknown move")
	}
	switch action {
	case "now":
		if j.View.State != "waiting" {
			return errors.New("This move isn't waiting")
		}
		j.Now = true
	case "cancel":
		if j.View.State != "waiting" && j.View.State != "failed" {
			return errors.New("This move has already started")
		}
		j.View.State = "cancelled"
	case "retry":
		if j.View.State != "failed" {
			return errors.New("This move hasn't failed")
		}
		for _, other := range m.jobs {
			if other.View.AgentID == j.View.AgentID && other.View.State != "moved" && other.View.State != "cancelled" && other.View.State != "failed" {
				return errors.New("This session is already moving")
			}
		}
		j.View.State, j.View.Reason, j.View.Detail = "waiting", "", ""
		j.Attempt++
		j.Guarded = false
		j.Interrupted = false
		j.Now = false
		j.ConversationDone = false
		j.Carried = ""
	default:
		return errors.New("Unknown move action")
	}
	if err := m.saveLocked(j); err != nil {
		return err
	}
	m.wakeLocked(id)
	return nil
}
func (m *Manager) Hold(agent, id, text string) (bool, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	for _, j := range m.jobs {
		if j.View.AgentID != agent {
			continue
		}
		for _, h := range j.Messages {
			if h.ID == id {
				if h.Text != text {
					return true, errors.New("message id was already used")
				}
				return true, nil
			}
		}
	}
	for _, j := range m.jobs {
		if j.View.AgentID != agent || j.View.State == "failed" || j.View.State == "cancelled" || j.View.State == "moved" {
			continue
		}
		if j.View.State != "waiting" {
			return true, errors.New("Prompts wait until the move finishes")
		}
		if id == "" {
			id = rand.Text()
		}
		j.Messages = append(j.Messages, held{ID: id, Text: text})
		return true, m.saveLocked(j)
	}
	return m.holdGuard(agent, id, text)
}
func (m *Manager) wakeLocked(id string) {
	if m.ctx == nil || m.running[id] {
		return
	}
	m.running[id] = true
	go m.work(m.ctx, id)
}
func (m *Manager) snapshot(id string) *job {
	m.mu.Lock()
	defer m.mu.Unlock()
	raw, _ := json.Marshal(m.jobs[id])
	var j job
	_ = json.Unmarshal(raw, &j)
	return &j
}
func (m *Manager) update(id string, f func(*job)) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	j := m.jobs[id]
	f(j)
	return m.saveLocked(j)
}
func (m *Manager) work(ctx context.Context, id string) {
	defer func() {
		m.mu.Lock()
		delete(m.running, id)
		j := m.jobs[id]
		if ctx.Err() == nil && j.View.State != "failed" && j.View.State != "cancelled" && j.View.State != "moved" {
			m.wakeLocked(id)
		}
		m.mu.Unlock()
	}()
	for ctx.Err() == nil {
		j := m.snapshot(id)
		if j.View.State == "failed" || j.View.State == "cancelled" || j.View.State == "moved" {
			if err := m.deliver(ctx, j); err != nil {
				log.Printf("session-move: delivery %q: %v", id, err)
				if !pause(ctx) {
					return
				}
				continue
			}
			return
		}
		err := m.advance(ctx, j)
		if ctx.Err() != nil {
			return
		}
		if err != nil {
			if m.snapshot(id).Started != "" || hosts.Disconnected(err) {
				if !pause(ctx) {
					return
				}
				continue
			}
			detail := ""
			if e, ok := errors.AsType[*proto.Error](err); ok {
				detail = e.Detail
			}
			_ = m.update(id, func(j *job) {
				j.Checkpoint, j.View.State, j.View.Reason, j.View.Detail = j.View.State, "failed", err.Error(), detail
			})
			continue
		}
		if !pause(ctx) {
			return
		}
	}
}
func pause(ctx context.Context) bool {
	select {
	case <-ctx.Done():
		return false
	case <-time.After(250 * time.Millisecond):
		return true
	}
}
func (m *Manager) advance(ctx context.Context, j *job) error {
	id := j.View.RequestID
	switch j.View.State {
	case "waiting":
		if !j.Guarded {
			if err := m.runtime.Checkpoint(ctx, j.View.AgentID); err != nil {
				return err
			}
			if _, err := m.runtime.Guard(ctx, j.View.AgentID, id, "wait"); err != nil {
				return err
			}
			return m.update(id, func(j *job) { j.Guarded = true })
		}
		if j.Now && !j.Interrupted {
			if err := m.runtime.Interrupt(ctx, j.View.AgentID); err != nil {
				return err
			}
			if err := m.update(id, func(j *job) { j.Interrupted = true }); err != nil {
				return err
			}
		}
		busy, err := m.runtime.Busy(ctx, j.View.AgentID)
		if err != nil {
			return err
		}
		if busy {
			return nil
		}
		source, err := m.runtime.Source(ctx, j.View.AgentID)
		if err != nil {
			return err
		}
		source.Summary.Access = machinepolicy.Ceiling(j.Source.Summary.Access, source.Summary.Access)
		messages, err := m.runtime.Guard(ctx, j.View.AgentID, id, "freeze")
		if err != nil {
			return err
		}
		return m.update(id, func(j *job) {
			j.Source = source
			for _, h := range messages {
				found := false
				for _, old := range j.Messages {
					found = found || old.ID == "source:"+h.ID
				}
				if !found {
					j.Messages = append(j.Messages, held{ID: "source:" + h.ID, Text: h.Text})
				}
			}
			if j.View.State == "waiting" {
				j.View.State = "packing"
			}
		})
	case "packing":
		src, err := m.runtime.Host(ctx, j.Source.Machine)
		if err != nil {
			return err
		}
		dst, err := m.runtime.Host(ctx, j.View.MachineID)
		if err != nil {
			return err
		}
		branch, err := src.git(j.Source.Summary.Cwd, nil, "symbolic-ref", "-q", "--short", "HEAD")
		if err != nil {
			return err
		}
		thread := isThread(src, j.Source)
		var project, targetBranch string
		var have []string
		if thread {
			// A thread's folder is new on dst, so the pack carries its whole history.
			have = []string{}
			if carry := "refs/anywhere/handoff/" + id; j.Thread && j.Placed != nil && ours(dst, j.Placed.Project, carry) {
				project = j.Placed.Project
			} else if project, err = freeFolder(dst, dst.Shared+"/sessions/"+baseName(j.Source.Project), carry); err != nil {
				return err
			}
			targetBranch = branch
		} else if project, targetBranch, err = m.projectThere(ctx, j, src, dst, branch); err != nil {
			return err
		}
		if !SignedIn(dst, j.View.Provider, m.runtime.Boat(j.View.MachineID)) {
			return fmt.Errorf("Sign in %s on %s", j.View.Provider, j.View.MachineName)
		}
		p, err := packTree(src, j.Source.Summary.Cwd, id, have)
		if err != nil {
			return err
		}
		paths := Paths(src, j.Source.Summary.Cwd)
		fingerprint, err := Fingerprint(src, j.Source.Summary.Cwd)
		if err != nil {
			return err
		}

		return m.update(id, func(j *job) {
			j.Source.Paths = paths
			j.TargetBranch = targetBranch
			j.Pack = &p
			j.Fingerprint = fingerprint
			j.View.Commits, j.View.Files, j.View.Bytes = p.Commits, p.Files, int64(len(p.Bundle))
			j.View.State, j.View.Step = "sending", "sending"
			if j.Placed != nil && j.Placed.Project != project {
				j.Prepared = false
			}
			j.Placed = &Placed{Project: project}
			j.Thread = thread
		})
	case "sending":
		dst, err := m.runtime.Host(ctx, j.View.MachineID)
		if err != nil {
			return err
		}
		bundle, err := Send(dst, *j.Pack, id)
		if err != nil {
			return err
		}
		return m.update(id, func(j *job) { j.Bundle = bundle; j.View.State, j.View.Step = "opening", "opening" })
	case "opening":
		return m.openThere(ctx, j)
	}
	return errors.New("unknown move state")
}

// projectThere is the project on dst the move's worktree goes in, cloned (or copied) there when dst lacks it and the
// move was told where to put it, and the branch the worktree takes.
func (m *Manager) projectThere(ctx context.Context, j *job, src, dst *Host, branch string) (string, string, error) {
	id := j.View.RequestID
	projects, err := m.runtime.Projects(ctx, j.View.MachineID)
	if err != nil {
		return "", "", err
	}
	origin, _ := src.origin(j.Source.Summary.Cwd)
	probe := Check(dst, projects, Wanted{Origin: origin, Repo: baseName(j.Source.Project), Branch: branch, Agent: j.View.Provider}, func(oid string) bool { return Holds(src, j.Source.Summary.Cwd, oid) })
	targetBranch := branch
	if len(probe.Problems) == 1 && probe.Problems[0].Kind == "branch" {
		stage := worktreeFor(j, dst, probe.Project)
		dir, err := dst.git(stage, nil, "rev-parse", "--absolute-git-dir")
		if err == nil {
			marker, err := dst.read(dir + "/zoes-move")
			if err != nil {
				marker, err = dst.read(stage + ".zoes-move")
			}
			if err == nil && string(marker) == "refs/anywhere/handoff/"+id {
				probe.Problems = nil
				if j.TargetBranch != "" {
					targetBranch = j.TargetBranch
				}
			}
		}
	}

	if len(probe.Problems) == 1 && probe.Problems[0].Kind == "branch" && m.returning(j.View.MachineID, probe.Project, branch) {
		oid, err := dst.git(probe.Project, nil, "rev-parse", "refs/heads/"+branch)
		if err == nil && Holds(src, j.Source.Summary.Cwd, oid) {
			probe.Problems = nil
			targetBranch = branch + "-" + id
		}
	}
	// A move told where to put a project the destination lacks clones (or copies) it there, as a move to a Boat machine does.
	asked := j.Into != "" || j.Copy
	if !probe.ReadyFor(m.runtime.Boat(j.View.MachineID)) && !(asked && len(probe.Problems) == 1 && probe.Problems[0].Kind == "project") {
		return "", "", probe.Problems[0]
	}
	if probe.Project == "" {
		for _, p := range probe.Problems {
			if p.Kind == "project" {
				into := p.Into
				if j.Into != "" {
					into = j.Into
				}
				clone, err := CloneProject(src, j.Source.Project, dst, origin, into, branch, id, j.Copy)
				if err != nil {
					return "", "", err
				}
				probe.Project = clone.Path
			}
		}
	}
	return probe.Project, targetBranch, nil
}

// isThread says whether the session is a thread: one in its own Scratch folder, directly in src's shared sessions folder.
func isThread(src *Host, s Source) bool {
	if s.Summary.Cwd != s.Project {
		return false
	}
	sessions, err := src.realpath(src.Shared + "/sessions")
	return err == nil && s.Project == sessions+"/"+baseName(s.Project)
}

// freeFolder is the first of base, base-2, … that no folder or other move holds, so a retried move finishes the folder it began.
func freeFolder(h *Host, base, carry string) (string, error) {
	for n := 1; n < 100; n++ {
		file := base
		if n > 1 {
			file = fmt.Sprintf("%s-%d", base, n)
		}
		if ours(h, file, carry) || !exists(h, file) && !exists(h, file+".zoes-move") {
			return file, nil
		}
	}
	return "", errors.New("no free folder")
}

// worktreeFor is where the move's worktree goes on dst, for a project there.
func worktreeFor(j *job, dst *Host, project string) string {
	if j.Worktree != "" {
		return j.Worktree
	}
	return dst.Shared + "/worktrees/" + baseName(project) + "/move-" + j.View.RequestID
}
func baseName(p string) string {
	p = strings.TrimRight(strings.ReplaceAll(p, `\`, "/"), "/")
	return p[strings.LastIndex(p, "/")+1:]
}

func (m *Manager) openThere(ctx context.Context, j *job) error {
	id := j.View.RequestID
	dst, err := m.runtime.Host(ctx, j.View.MachineID)
	if err != nil {
		return err
	}
	if j.Placed.Path == "" {
		file := worktreeFor(j, dst, j.Placed.Project)
		if !exists(dst, j.Bundle) {
			if _, err = Send(dst, *j.Pack, id); err != nil {
				return err
			}
		}
		var placed Placed
		if j.Thread {
			placed, err = PlaceHere(dst, j.Placed.Project, j.Bundle, *j.Pack)
		} else {
			placed, err = PlaceBranchAt(dst, j.Placed.Project, file, j.Bundle, *j.Pack, j.TargetBranch, false)
		}
		if err != nil {
			return err
		}
		if err = m.update(id, func(j *job) { j.Placed = &placed; j.View.NewPath = placed.Path }); err != nil {
			return err
		}
		j = m.snapshot(id)
	}
	boat := m.runtime.Boat(j.View.MachineID)
	if (boat || j.Files != nil) && !j.Prepared {
		src, err := m.runtime.Host(ctx, j.Source.Machine)
		if err != nil {
			return err
		}
		if j.Files != nil {
			_, err = CopyChosen(src, j.Source.Project, dst, j.Placed.Path, *j.Files)
		} else {
			_, err = CopyFiles(src, j.Source.Project, dst, j.Placed.Path)
		}
		if err != nil {
			return err
		}
		if boat {
			if _, err = Setup(dst, j.Placed.Project, j.Placed.Path); err != nil {
				return err
			}
		}
		if err = m.update(id, func(j *job) { j.Prepared = true }); err != nil {
			return err
		}
		j = m.snapshot(id)
	}
	if !j.View.SummaryOnly && !j.ConversationDone {
		src, err := m.runtime.Host(ctx, j.Source.Machine)
		if err != nil {
			return err
		}
		t, err := FindTranscript(src, j.View.Provider, j.Source.Summary.ProviderSessionID)
		if err != nil {
			t, err = LatestTranscript(src, j.View.Provider, j.Source.Summary.Cwd)
		}
		if err != nil && (j.Source.Asked != "" || j.Source.Replied != "") {
			return err
		}
		if err == nil {
			if _, err = Carry(src, dst, t, Paths(src, j.Source.Summary.Cwd), j.Placed.Path); err != nil {
				return err
			}
		}
		if err = m.update(id, func(j *job) { j.Carried = t.ID; j.ConversationDone = true }); err != nil {
			return err
		}

		j = m.snapshot(id)
	}
	if j.Started == "" {
		s := j.Source.Summary
		spec := proto.LaunchSpec{Project: j.Placed.Project, Checkout: proto.Checkout{Worktree: j.Placed.Path}, Provider: s.Provider, Model: s.Model, Effort: s.Effort, Access: s.Access, Chat: s.ChatOnly, Fork: j.Carried}
		if j.View.SummaryOnly {
			spec.Prompt = textThere(Draft(Known{Title: s.Title, Branch: j.Pack.Branch, Files: j.Pack.Files, Asked: j.Source.Asked, Replied: j.Source.Replied}), j.Source.Paths, j.Placed.Path)
		}
		opened, err := m.runtime.Open(ctx, j.View.MachineID, fmt.Sprintf("%s-%d", id, j.Attempt), spec)
		if opened != "" {
			if saveErr := m.update(id, func(j *job) { j.Started = opened; j.View.NewAgentID = opened }); saveErr != nil {
				return saveErr
			}
		}
		if err != nil {
			return err
		}
		j = m.snapshot(id)
	}
	if err = m.runtime.Configure(ctx, j.Started, j.Source.Summary); err != nil {
		return err
	}
	if err = m.runtime.Close(ctx, j.View.AgentID); err != nil {
		return err
	}
	if err = m.runtime.Untrack(ctx, j.Source.Machine, j.Source.Summary.Cwd); err != nil {
		return err
	}
	return m.update(id, func(j *job) {
		j.View.State = "moved"
		j.View.MovedAt = time.Now().UnixMilli()
	})
}
func (m *Manager) deliver(ctx context.Context, j *job) error {
	action := "release"
	if j.View.State == "moved" {
		action = "complete"
	}
	if _, err := m.runtime.Guard(ctx, j.View.AgentID, j.View.RequestID, action); err != nil {
		return err
	}
	target := j.View.AgentID
	if j.View.State == "moved" {
		target = j.Started
	}
	for _, h := range j.Messages {
		if h.Delivered {
			continue
		}
		if err := func() error {
			if j.View.State != "moved" && strings.HasPrefix(h.ID, "source:") {
				return nil
			}
			text := h.Text
			if j.View.State == "moved" {
				text = textThere(text, j.Source.Paths, j.Placed.Path)
			}
			return m.runtime.Deliver(ctx, target, "move-message:"+j.View.RequestID+":"+h.ID, text)
		}(); err != nil {
			return err
		}
		if err := m.update(j.View.RequestID, func(j *job) {
			for i := range j.Messages {
				if j.Messages[i].ID == h.ID {
					j.Messages[i].Delivered = true
				}
			}
		}); err != nil {
			return err
		}
	}
	latest := m.snapshot(j.View.RequestID)
	if latest.View.State == "waiting" {
		_, err := m.runtime.Guard(ctx, j.View.AgentID, j.View.RequestID, "wait")
		return err
	}

	return nil
}
func Fingerprint(h *Host, cwd string) (string, error) {
	r, err := h.op(ops.Msg{Op: "fs.fingerprint", Path: cwd})
	return r.Text, err
}

func (m *Manager) Delete(ctx context.Context, id string, force bool) error {
	j := m.snapshot(id)
	if j.View.RequestID == "" || j.View.State != "moved" || !j.View.CanDelete {
		return errors.New("No old worktree to delete")
	}
	if j.View.OldDeleted {
		return nil
	}
	src, err := m.runtime.Host(ctx, j.Source.Machine)
	if err != nil {
		return err
	}
	if !exists(src, j.Source.Summary.Cwd) {
		return m.update(id, func(j *job) { j.View.OldDeleted = true; j.View.NeedsConfirm = false })
	}
	current, err := Fingerprint(src, j.Source.Summary.Cwd)
	if err != nil {
		return err
	}
	if current != j.Fingerprint && !force {
		return m.update(id, func(j *job) { j.View.NeedsConfirm = true })
	}
	if _, err = src.git(j.Source.Project, nil, "worktree", "remove", "--force", j.Source.Summary.Cwd); err != nil {
		return err
	}
	return m.update(id, func(j *job) { j.View.OldDeleted = true; j.View.NeedsConfirm = false })
}

func (m *Manager) returning(machine, project, branch string) bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	for _, j := range m.jobs {
		if j.View.State == "moved" && j.Source.Machine == machine && j.Source.Project == project && j.Pack != nil && j.Pack.Branch == branch {
			return true
		}
	}
	return false
}
