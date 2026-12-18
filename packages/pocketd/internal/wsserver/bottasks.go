package wsserver

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"maps"
	"slices"
	"sync"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/hosts"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// taskVerb serves the bot.tasks.v1 verbs: to the owner's clients, and to the owner's pocketd on another computer for a
// bot of its that runs here. A bot that runs on a linked host has them answered there.
func (c *conn) taskVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotTasks) {
		return proto.ErrMalformed
	}
	if m.Type == "bot.tasks.list" && m.UnwatchTasks {
		c.tasksMu.Lock()
		if c.tasksBot == m.BotID {
			c.stopWatchingTasks()
		}
		c.tasksMu.Unlock()
		c.send(proto.NewBotTasks(m.ID, m.BotID, proto.TaskCounts{}, nil, ""))
		return nil
	}
	b, err := c.s.Bots.Bot(m.BotID)
	if err != nil {
		c.taskDone(m.ID, err)
		return nil
	}
	if m.Type == "bot.tasks.list" {
		// Watched before the read, so a change committed in between is told rather than missed.
		c.watchTasks(b)
	}
	if b.RunsOn != "" {
		go c.forwardTask(b.RunsOn, m)
		return nil
	}
	reply, err := c.s.taskReply(m)
	if err != nil {
		c.taskDone(m.ID, err)
		return nil
	}
	c.send(reply)
	return nil
}

// taskReply is the answer to m, a bot.tasks.v1 verb for a bot that runs here.
func (s *Server) taskReply(m proto.ClientMessage) (any, error) {
	e := s.Orch
	if m.Type == "bot.tasks.list" {
		agents, err := s.Bots.AgentsOf(m.BotID)
		if err != nil {
			return nil, err
		}
		tasks, err := e.Store().Workers(agents)
		if err != nil {
			return nil, err
		}
		counts, page, next, err := orch.InboxPage(tasks, m.BotID, m.TaskGroup, m.TaskCursor, m.PageLimit)
		if err != nil || m.CountOnly {
			return proto.NewBotTasks(m.ID, m.BotID, counts, nil, ""), err
		}
		return proto.NewBotTasks(m.ID, m.BotID, counts, e.Store().Rows(page), next), nil
	}
	t, err := e.Store().BotWorker(s.Bots, m.BotID, m.TaskID)
	if err != nil {
		return nil, err
	}
	scope := m.BotID + "\x00" + m.TaskID
	switch m.Type {
	case "bot.task.detail":
		n, err := e.Store().CommentCount(t.TaskID)
		if err != nil {
			return nil, err
		}
		return proto.NewBotTaskDetail(m.ID, m.BotID, WireDelegation(e, t), t.Brief, e.Store().Steps(t), n), nil
	case "bot.task.activity":
		comments, _, err := e.Store().Comments(t.TaskID, "", "", 0)
		if err != nil {
			return nil, err
		}
		events, err := e.Store().Activity(t, comments)
		if err != nil {
			return nil, err
		}
		page, next, err := orch.PageEvents(events, scope, m.TaskCursor, m.PageLimit)
		return proto.NewBotTaskActivity(m.ID, m.BotID, t.TaskID, page, next), err
	case "bot.task.comments":
		page, next, err := e.Store().Comments(t.TaskID, scope, m.TaskCursor, orch.PageSize(m.PageLimit))
		return proto.NewBotTaskComments(m.ID, m.BotID, t.TaskID, page, next), err
	case "bot.task.comment":
		c, err := e.Comment(t.TaskID, proto.TaskComment{ID: m.CommentID, AuthorKind: proto.AuthorOwner, AuthorID: "owner", Text: m.Text, CreatedAt: time.Now().UnixMilli()})
		return proto.NewBotTaskComment(m.ID, m.BotID, t.TaskID, c), err
	}
	return nil, proto.ErrMalformed
}

// taskDone answers request id with err, keeping its code.
func (c *conn) taskDone(id string, err error) {
	var f *orch.Failure
	switch {
	case errors.Is(err, botstore.ErrUnknown):
		c.send(proto.NewErrorCode(id, proto.CodeUnknownBot, "This bot no longer exists"))
	case errors.As(err, &f):
		c.send(proto.NewErrorCode(id, f.Code, f.Message))
	case errors.Is(err, proto.ErrMalformed):
		c.send(proto.NewErrorCode(id, orch.CodeInvalid, "Malformed request"))
	default:
		log.Printf("bots: tasks: %v", err)
		c.send(proto.NewError(id, err.Error()))
	}
}

// watchTasks has this conn told of the changes to bot b's tasks from now on, and no more of another bot's.
func (c *conn) watchTasks(b botstore.Bot) {
	c.tasksMu.Lock()
	defer c.tasksMu.Unlock()
	if c.tasksBot == b.ID && c.tasksHost == b.RunsOn {
		return
	}
	c.stopWatchingTasks()
	if _, loaded := c.s.taskFeeds.LoadOrStore(c, nil); !loaded {
		go func() {
			<-c.ctx.Done()
			c.s.taskFeeds.Delete(c)
			c.tasksMu.Lock()
			c.stopWatchingTasks()
			c.tasksMu.Unlock()
		}()
	}
	c.tasksBot, c.tasksHost = b.ID, b.RunsOn
	if b.RunsOn != "" && c.s.Hosts != nil {
		ctx, cancel := context.WithCancel(c.ctx)
		c.unwatchTasks = cancel
		go c.relayTasks(ctx, b.RunsOn, b.ID)
	}
}

func (c *conn) stopWatchingTasks() {
	if c.unwatchTasks != nil {
		c.unwatchTasks()
		c.unwatchTasks = nil
	}
	c.tasksBot, c.tasksHost = "", ""
}

// relayWait is how long a dropped watch of a linked host's bot waits before watching again.
const relayWait = 5 * time.Second

// relayTasks tells this conn of what the linked host bot runs on says changed of its tasks, until ctx ends. When the
// link drops, everything may have changed meanwhile.
func (c *conn) relayTasks(ctx context.Context, host, bot string) {
	for ctx.Err() == nil {
		err := c.s.Hosts.WatchBotTasks(ctx, host, bot, func(raw []byte) {
			var ch proto.BotTasksChanged
			if json.Unmarshal(raw, &ch) == nil && ch.BotID == bot {
				c.send(ch)
			}
		})
		if ctx.Err() != nil {
			return
		}
		if err != nil {
			log.Printf("bots: watching the tasks of %s on %s: %v", bot, host, err)
		}
		c.send(proto.NewBotTasksChanged(bot, "", nil))
		select {
		case <-ctx.Done():
		case <-time.After(relayWait):
		}
	}
}

// forwardTask has the linked host bot m.BotID runs on answer m, and passes its answer on: the ids of its sessions and
// asks tagged with the host, as this computer's mirror of them is.
func (c *conn) forwardTask(host string, m proto.ClientMessage) {
	if c.s.Hosts == nil {
		c.taskDone(m.ID, &orch.Failure{Code: orch.CodeUnavailable, Message: "Linked hosts are off"})
		return
	}
	msg := map[string]any{"type": m.Type, "botId": m.BotID}
	for k, v := range map[string]string{"taskId": m.TaskID, "group": m.TaskGroup, "cursor": m.TaskCursor, "commentId": m.CommentID} {
		if v != "" {
			msg[k] = v
		}
	}
	if m.PageLimit > 0 {
		msg["limit"] = m.PageLimit
	}
	if m.CountOnly {
		msg["countOnly"] = true
	}
	if m.Type == "bot.task.comment" {
		msg["text"] = m.Text
	}
	raw, err := c.s.Hosts.BotTasks(c.ctx, host, msg)
	if err != nil {
		var refused hosts.Refusal
		if errors.As(err, &refused) {
			refused.Reply.ID = m.ID
			c.send(refused.Reply)
			return
		}
		c.taskDone(m.ID, &orch.Failure{Code: orch.CodeUnavailable, Message: err.Error()})
		return
	}
	out, err := retagTask(host, m.ID, raw)
	if err != nil {
		c.taskDone(m.ID, err)
		return
	}
	c.send(json.RawMessage(out))
}

// retagTask is reply raw from host with request id id, and the host's session and request ids tagged.
func retagTask(host, id string, raw []byte) ([]byte, error) {
	var head struct{ Type string }
	if err := json.Unmarshal(raw, &head); err != nil {
		return nil, err
	}
	tag := func(s *string) {
		if *s != "" && !hosts.Tagged(*s) {
			*s = hosts.Tag(host, *s)
		}
	}
	var v any
	switch head.Type {
	case "bot.task.detail":
		var d proto.BotTaskDetail
		if err := json.Unmarshal(raw, &d); err != nil {
			return nil, err
		}
		tag(&d.Delegation.ParentID)
		tag(&d.Delegation.ChildID)
		if a := d.Delegation.Ask; a != nil {
			tag(&a.RequestID)
			tag(&a.AgentID)
		}
		d.ID = id
		v = d
	case "bot.task.activity":
		var a proto.BotTaskActivity
		if err := json.Unmarshal(raw, &a); err != nil {
			return nil, err
		}
		for i := range a.Events {
			tag(&a.Events[i].RequestID)
		}
		a.ID = id
		v = a
	default:
		var o map[string]json.RawMessage
		if err := json.Unmarshal(raw, &o); err != nil {
			return nil, err
		}
		o["id"], _ = json.Marshal(id)
		v = o
	}
	return json.Marshal(v)
}

// taskNews coalesces the changes to bots' tasks, so a burst of them is told once.
type taskNews struct {
	mu      sync.Mutex
	pending map[[2]string]map[string]bool
}

// taskNewsWait is how long a change waits for the others of its burst.
const taskNewsWait = 150 * time.Millisecond

// TasksChanged tells the conns watching bot's tasks that sections of task changed ("" for any task).
func (s *Server) TasksChanged(bot, task string, sections ...string) {
	n := &s.taskNews
	n.mu.Lock()
	defer n.mu.Unlock()
	if n.pending == nil {
		n.pending = map[[2]string]map[string]bool{}
		time.AfterFunc(taskNewsWait, s.tellTasks)
	}
	key := [2]string{bot, task}
	if n.pending[key] == nil {
		n.pending[key] = map[string]bool{}
	}
	for _, sec := range sections {
		n.pending[key][sec] = true
	}
}

func (s *Server) tellTasks() {
	n := &s.taskNews
	n.mu.Lock()
	pending := n.pending
	n.pending = nil
	n.mu.Unlock()
	s.taskFeeds.Range(func(k, _ any) bool {
		c := k.(*conn)
		c.tasksMu.Lock()
		bot := c.tasksBot
		c.tasksMu.Unlock()
		for key, sections := range pending {
			if key[0] == bot {
				c.send(proto.NewBotTasksChanged(key[0], key[1], slices.Sorted(maps.Keys(sections))))
			}
		}
		return true
	})
}

// OrchChanged tells the watching conns of the tasks c changed: a worker's state, its asks, its work, or comments.
func (s *Server) OrchChanged(c orch.Change) {
	if s.Bots == nil || s.Orch == nil {
		return
	}
	for _, t := range c.Delegations {
		s.workerChanged(t, proto.SectionList, proto.SectionDetail, proto.SectionActivity)
	}
	for _, task := range c.Comments {
		ts, err := s.Orch.Store().Delegations(`task_id = ?`, task)
		if err != nil {
			log.Printf("bots: task %s: %v", task, err)
		}
		for _, t := range ts {
			s.workerChanged(t, proto.SectionComments, proto.SectionActivity, proto.SectionDetail)
		}
	}
}

func (s *Server) workerChanged(t orch.Delegation, sections ...string) {
	if !orch.IsWorker(t) {
		return
	}
	if run, err := s.Bots.RunOfAgent(t.ParentID); err == nil && run.BotID != "" {
		s.TasksChanged(run.BotID, t.TaskID, sections...)
	}
}
