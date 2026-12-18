package main

import (
	"cmp"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/automation"
	"pocketd/internal/checkpoint"
	"pocketd/internal/config"
	"pocketd/internal/handoff"
	"pocketd/internal/hosts"
	"pocketd/internal/hub"
	"pocketd/internal/launch"
	"pocketd/internal/mcp"
	"pocketd/internal/orch"
	"pocketd/internal/orchhost"
	"pocketd/internal/proto"
	"pocketd/internal/rewind"
	"pocketd/internal/state"
	"pocketd/internal/worktree"
	"pocketd/internal/wsserver"
)

type orchestrator struct {
	store  *orch.Store
	sink   *orch.Sink
	engine *orch.Engine
	host   *orchhost.Host
	tools  *mcp.Toolkit
	server *mcp.Server
	ln     net.Listener
	// checkpoints keeps each chat turn's work tree.
	checkpoints *rewind.Tracker
	// tasksChanged hears what changed of the bots' tasks, for their inboxes; set once the ws server is.
	tasksChanged atomic.Pointer[func(orch.Change)]
}

func (o *orchestrator) tellTasks(c orch.Change) {
	if f := o.tasksChanged.Load(); f != nil {
		(*f)(c)
	}
}

func busy(status string) bool { return status == "working" || status == "needsYou" }

// openOrchestrator sets the registry's sink, so it runs before any agent is added.
// inherited is the MCP listener's fd an upgrading pocketd handed down, or 0.
func openOrchestrator(home string, settings *config.Settings, reg *agent.Registry, h *hub.Hub, inherited int) (*orchestrator, error) {
	store, err := orch.Open(home)
	if err != nil {
		return nil, err
	}
	o := &orchestrator{store: store, sink: orch.NewSink(store)}
	o.sink.Mirrored = hosts.Tagged
	reg.Sink = o.sink
	reg.Lineage = store.Lineage
	reg.History = store.History
	port := settings.MCPPort()
	if inherited > 0 {
		if o.ln, err = handoff.Inherit(inherited); err != nil {
			log.Printf("mcp: handed-down listener: %v", err)
		}
	}
	if o.ln == nil {
		o.ln, err = net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", port))
	}
	if err != nil {
		// Agents still running hold the saved port, so it isn't swapped for a free one; their tools stay off, the rest of pocketd goes on.
		log.Printf("mcp: tools are off: %v", err)
	}
	if o.ln != nil && port == 0 {
		port = o.ln.Addr().(*net.TCPAddr).Port
		if err := settings.SetMCPPort(port); err != nil {
			log.Printf("mcp: saving port: %v", err)
		}
	}
	o.host = &orchhost.Host{Registry: reg, Tokens: mcp.NewTokens(store), StateDir: filepath.Join(home, "state")}
	o.host.Tokens.Live = func(terminal string) bool { _, ok := o.host.SessionIn(terminal); return ok }
	if o.ln != nil {
		o.host.URL = fmt.Sprintf("http://127.0.0.1:%d/mcp", port)
		mcp.HookBase = fmt.Sprintf("http://127.0.0.1:%d", port)
	}
	e := orch.NewEngine(store, o.host)
	// Effects wait until run, after the restore: an agent one acts on may not be listed before.
	e.Pause()
	o.host.SetEngine(e)
	o.engine = e
	e.Agent = orchhost.AgentInfo
	e.Bots, e.Refused = o.host.Hop, o.host.HopRefused
	e.Limits = func() orch.Limits {
		d, s, m := settings.Limits()
		return orch.Limits{Depth: d, PerSession: s, PerMac: m}
	}
	e.Live = func(id string) (orch.Session, bool) {
		a, err := reg.Get(id)
		if err != nil {
			return orch.Session{}, false
		}
		s := a.Summary()
		o := orch.Session{ID: s.ID, Agent: s.Provider, Access: s.Access, Status: s.Status, Project: s.Project, Cwd: s.Cwd, Worktree: s.Worktree, Title: s.Title,
			Conversation: s.ProviderSessionID, Terminal: s.TerminalID, CreatedAt: s.CreatedAt}
		// Every bot session is a Bot to the rules, with a template role or none, and so is a bot's worker.
		if s.Bot != nil {
			o.Bot = s.Bot.Role
			if o.Bot == "" {
				o.Bot = "bot"
			}
		}
		return o, true
	}
	news := taskNews{store: store}
	publish := func(t orch.Delegation) {
		h.Publish(proto.NewDelegationUpdate(t.ParentID, wsserver.WireDelegation(e, t)))
	}
	e.OnChange = func(c orch.Change) {
		for _, t := range c.Delegations {
			if t.Terminal() && o.host.Tasks != nil {
				o.host.EndTask(t.TaskID)
			}
			news.tell(t.TaskID, func(t orch.Delegation) {
				publish(t)
				o.host.Changed(t)
			})
			if t.ChildID != "" {
				// A change to an older task of the child, as its read result, leaves the child showing its newest.
				if a, err := reg.Get(t.ChildID); err == nil {
					if ref := e.Store().Lineage(t.ChildID).Delegation; ref != nil {
						a.SetDelegation(ref)
					}
				}
			}
		}
		for _, s := range c.Queues {
			h.Publish(proto.NewQueueUpdate(s, wsserver.QueueEntries(e, s)))
		}
		o.tellTasks(c)
	}
	o.checkpoints = &rewind.Tracker{Store: store, Registry: reg, Publish: h.Publish, Git: checkpoint.Git{Env: func() []string {
		if o.host.LoginEnv != nil {
			return o.host.LoginEnv()
		}
		return nil
	}}}
	o.host.Checkpoints = o.checkpoints
	o.checkpoints.Stop = func(session string) error {
		_, err := e.DispatchWait(orch.Command{Kind: orch.CmdSessionStop, Session: session}, 30*time.Second)
		return err
	}
	// The sink hands turn changes to their own goroutine: capturing a turn's end takes git a while, and the sink's
	// writes, the turn's items among them, mustn't wait on it.
	turns := make(chan orch.TurnChange, 1024)
	go func() {
		for c := range turns {
			// The turn's end is captured before the engine sends what waits for the session, whose turn would change it.
			if busy(c.From) && !busy(c.To) {
				o.checkpoints.End(context.Background(), c.Session)
			}
			e.OnTurn(c)
		}
	}()
	o.sink.OnTurn = func(c orch.TurnChange) { turns <- c }
	o.sink.OnWork = workShown(func(session string) {
		ts, err := store.Delegations(`child_id = ? AND status = ?`, session, orch.TaskWorking)
		if err != nil {
			log.Printf("orch: work of %s: %v", session, err)
		}
		for _, t := range ts {
			news.tell(t.TaskID, publish)
		}
		o.tellTasks(orch.Change{Delegations: ts})
	})
	o.tools = mcp.NewToolkit(o.host)
	o.tools.Pages = filepath.Join(home, "state", "pages")
	e.OnClosed = func(session string) {
		o.host.Closed(session)
		if a, err := reg.Get(session); err == nil {
			o.tools.Forget(a.Summary().TerminalID)
		}
	}
	o.server = &mcp.Server{Tokens: o.host.Tokens, Tools: o.tools, Version: versionString()}
	return o, nil
}

const workEvery = time.Second

// taskNews tells of a task as it is stored by then, one at a time: changes are heard after they commit, in any order, and
// an older one told last would stay on show.
type taskNews struct {
	mu    sync.Mutex
	store *orch.Store
}

func (n *taskNews) tell(id string, show func(orch.Delegation)) {
	n.mu.Lock()
	defer n.mu.Unlock()
	ts, err := n.store.Delegations(`task_id = ?`, id)
	if err != nil {
		log.Printf("orch: task %s: %v", id, err)
	}
	for _, t := range ts {
		show(t)
	}
}

// workShown has show called with each session it hears, at most once per workEvery, off the caller's goroutine.
func workShown(show func(session string)) func(session string) {
	var mu sync.Mutex
	waiting := map[string]bool{}
	return func(session string) {
		mu.Lock()
		defer mu.Unlock()
		if waiting[session] {
			return
		}
		waiting[session] = true
		time.AfterFunc(workEvery, func() {
			mu.Lock()
			delete(waiting, session)
			mu.Unlock()
			show(session)
		})
	}
}

// ask records a broker ask: AskUserQuestion is a question, anything else a permission ask.
func (o *orchestrator) ask(req proto.PermissionRequest) {
	if req.ToolName == "AskUserQuestion" && !req.OwnerOnly {
		o.engine.AskOpened(req.AgentID, req.RequestID, "question", req.Detail.Input)
		return
	}
	payload, _ := json.Marshal(orch.PermissionOf(req))
	o.engine.AskOpened(req.AgentID, req.RequestID, "permission", payload)
}

func (o *orchestrator) run(ctx context.Context) {
	o.engine.FailOrphans()
	if err := o.engine.Recover(); err != nil {
		log.Printf("orch: recover: %v", err)
	}
	o.engine.Resume()
	o.host.AskStarts()
	if o.ln != nil {
		go func() {
			if err := o.server.Serve(ctx, o.ln); err != nil {
				log.Printf("mcp: %v", err)
			}
		}()
	}
	prune := time.NewTicker(time.Hour)
	defer prune.Stop()
	for {
		now := time.Now()
		// What Prune drops unarchived, no lineage would hold again.
		if err := o.store.Archive(now, worktree.InMade); err != nil {
			log.Printf("orch: archive: %v", err)
		} else if err := o.store.Prune(now); err != nil {
			log.Printf("orch: prune: %v", err)
		} else if err := o.checkpoints.Prune(ctx); err != nil {
			log.Printf("checkpoint: prune: %v", err)
		}
		select {
		case <-ctx.Done():
			return
		case <-prune.C:
		}
	}
}

// saved keeps in the store what a restart brings back, as terminals.json
// was just written with it; the file stays for a downgraded pocketd to read.
func (o *orchestrator) saved(f state.File) {
	entries := map[string][]byte{}
	for _, e := range f.Terminals {
		if e.AgentID != "" {
			entries[e.AgentID], _ = json.Marshal(e)
		}
	}
	if err := o.store.SetRestorable(entries); err != nil {
		log.Printf("orch: saving the sessions to restore: %v", err)
	}
}

// restoring is what a cold start brings back: the store's sessions, unless
// terminals.json at path was written by a pocketd without the store.
func (o *orchestrator) restoring(path string) state.File {
	_, err := os.Stat(path)
	found := err == nil
	file, err := state.Load(path)
	if err != nil {
		log.Print(err)
		found = false
	}
	entries, err := o.store.Restorable()
	if err != nil {
		log.Printf("orch: sessions to restore: %v; restoring from %s", err, path)
		return file
	}
	var stored []state.Terminal
	for _, raw := range entries {
		var e state.Terminal
		if json.Unmarshal(raw, &e) == nil {
			stored = append(stored, e)
		}
	}
	f, fromFile := state.Restoring(file, found, stored)
	if fromFile {
		o.takeIn(f.Terminals)
	}
	return f
}

// takeIn makes a store session of each terminal entry that held one, with
// the conversation, transcript, access and launch it was saved with: what an
// upgrade from a pocketd without the store hands down or left on disk.
func (o *orchestrator) takeIn(entries []state.Terminal) {
	var sessions []orch.Session
	for _, e := range entries {
		if e.AgentID == "" {
			continue
		}
		l := state.Launch{}
		if e.Launch != nil {
			l = *e.Launch
		}
		sessions = append(sessions, orch.Session{ID: e.AgentID, Agent: e.Provider, Cwd: e.LaunchDir, Terminal: e.TerminalID, Conversation: e.ConversationID,
			Access: l.Access, Model: l.Model, Effort: l.Effort, Pinned: e.Pinned, Chat: e.Chat, Origin: e.Origin, Status: cmp.Or(e.Status, "idle"), Failed: e.Failed, CreatedAt: e.CreatedAt})
	}
	if err := o.store.Import(sessions); err != nil {
		log.Printf("orch: taking in the sessions saved: %v", err)
	}
	o.saved(state.File{Terminals: entries})
}

// openSessions reads the store's open sessions with what the sink hasn't
// written yet laid over them, so a session just closed isn't read as open and
// the read doesn't wait on the sink.
func (o *orchestrator) openSessions() ([]orch.Session, error) {
	return o.sink.OpenSessions()
}

// session is id's, or what lineage keeps of it past retention.
func (o *orchestrator) session(id string) (*orch.Session, error) {
	o.sink.Flush()
	x, err := o.store.Session(id)
	if x == nil && err == nil {
		return o.store.Archived(id)
	}
	return x, err
}

func (o *orchestrator) subagentTrees(tree string, treeOf func(cwd string, at int64) string) (orch.Subtrees, error) {
	o.sink.Flush()
	return o.store.SubagentTrees(tree, treeOf)
}

// closeAbsent closes each session the store keeps open that this start
// brought back neither restored nor handed down, as a close does: through
// the engine's close hook, which revokes its MCP token.
func (o *orchestrator) closeAbsent(reg *agent.Registry) {
	closed, err := o.store.CloseAbsent(func(id string) bool {
		_, err := reg.Get(id)
		return err == nil
	})
	if err != nil {
		log.Printf("orch: closing the sessions left behind: %v", err)
	}
	for _, id := range closed {
		o.engine.OnClosed(id)
	}
}

func (o *orchestrator) handover() {
	o.engine.Drain(5 * time.Second)
	o.sink.Flush()
}

func (o *orchestrator) close() {
	o.engine.Close()
	o.sink.Close()
}

// postBound is automation.Scheduler.Post: it sends an automation's prompt to the open session it is bound to,
// unless that session now runs with broader access than the automation.
func postBound(reg *agent.Registry, e *orch.Engine) func(string, proto.Automation) (launch.Result, int64, string, bool) {
	return func(runID string, a proto.Automation) (launch.Result, int64, string, bool) {
		bound, err := reg.Get(a.Bound)
		if err != nil || bound.Turn() == "closed" || orch.Broader(bound.Summary().Access, cmp.Or(a.Access, "settings")) {
			return launch.Result{}, 0, "", false
		}
		_, after := bound.Timeline.State()
		r, err := e.Dispatch(orch.NewCommand("automation:"+runID, orch.CmdMessageSend, a.Bound, orch.SendPayload{Text: a.Prompt, Origin: orch.OriginUser}))
		if err != nil {
			return launch.Result{}, 0, "", false
		}
		var sent struct{ EntryID string }
		json.Unmarshal(r.Result, &sent)
		return launch.Result{AgentID: a.Bound, TerminalID: bound.Summary().TerminalID}, after, sent.EntryID, true
	}
}

// queuedEntry is automation.Entry over the store's queue.
func queuedEntry(store *orch.Store) automation.Entry {
	return func(session, id string) (string, string) {
		q, _ := store.Queue(session, false)
		i := slices.IndexFunc(q, func(e orch.QueueEntry) bool { return e.ID == id })
		if i < 0 {
			return "", ""
		}
		return q[i].Text, q[i].State
	}
}

type schedules struct {
	store     *automation.Store
	scheduler *automation.Scheduler
}

func (s schedules) List() []proto.Automation {
	list, _ := s.store.Snapshot()
	return list
}

func (s schedules) Save(a proto.Automation) (proto.Automation, error) {
	return s.store.Save(a, time.Now())
}

func (s schedules) Delete(id string) error                 { return s.store.Delete(id) }
func (s schedules) RunNow(id string) (proto.Run, error)    { return s.scheduler.RunNow(id) }
func (s schedules) Get(id string) (proto.Automation, bool) { return s.store.Automation(id) }

func hooks(s mcp.Schedules) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost {
			http.Error(w, "POST only", http.StatusMethodNotAllowed)
			return
		}
		id, token, _ := strings.Cut(strings.TrimPrefix(r.URL.Path, "/hooks/"), "/")
		a, ok := s.Get(id)
		if !ok || !a.Webhook || !a.Enabled || a.WebhookToken == "" || subtle.ConstantTimeCompare([]byte(token), []byte(a.WebhookToken)) != 1 {
			http.NotFound(w, r)
			return
		}
		body, _ := io.ReadAll(io.LimitReader(r.Body, 1<<20))
		if a.WebhookSecret != "" {
			mac := hmac.New(sha256.New, []byte(a.WebhookSecret))
			mac.Write(body)
			want := hex.EncodeToString(mac.Sum(nil))
			if !hmac.Equal([]byte(want), []byte(r.Header.Get("X-Anywhere-Signature"))) {
				http.Error(w, "bad signature", http.StatusUnauthorized)
				return
			}
		}
		run, err := s.RunNow(id)
		if err != nil {
			http.Error(w, err.Error(), http.StatusConflict)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusAccepted)
		fmt.Fprintf(w, `{"runId":%q}`, run.ID)
	})
}
