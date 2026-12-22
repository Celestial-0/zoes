package codex

import (
	"bytes"
	"context"
	"encoding/json"
	"log"
	"slices"
	"strings"
	"sync"
	"time"

	"pocketd/internal/broker"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

type Sink interface {
	Apply(timeline.Event)
	SetTitle(string)
	SetTokens(used, window int64)
	SetModel(string)
	SetEffort(string)
	// Running is the calls the agent shows running.
	Running() []string
}

// Session follows one thread: it maps app-server items to timeline events
// and forwards approvals to the phone.
type Session struct {
	// Shown is whether the agent already shows the thread's history, as a
	// moved agent does: a resume replays none of it.
	Shown bool
	// beside is a thread the TUI drives, which pocketd follows.
	beside  bool
	c       *Client
	agentID string
	sink    Sink
	broker  *broker.Broker
	ctx     context.Context
	cancel  context.CancelFunc

	mu     sync.Mutex
	ready  bool
	queued []func()
	// streamed holds the messages that came as deltas, each with the end of its text not shown yet (see fileLinks).
	streamed map[string]string
	details  map[string]proto.ToolDetail
	// midTurn is a turn that was under way at replay: deltas of a message it
	// started before then would show only its tail, so its completion shows it.
	midTurn bool
	live    map[string]bool // messages started since replay
	// turning is whether a turn is under way, and begun whether it has shown
	// an item: codex echoes a prompt sent mid-turn into it, a steer that
	// leaves its calls running. A goal's turn starts with no prompt.
	turning, begun bool
	// thread is the one followed. Its sub-agents' threads send on the same
	// connection; agents maps each to the call that spawned it.
	thread string
	agents map[string]string
	// said is each running sub-agent's latest message, by its call: its report.
	said map[string]string
	// kids is each sub-agent's history at resume, by its thread, for replay to nest under its call.
	kids map[string][]turn
	// turns are the ids of the thread's turns, oldest first, as far back as its resume read.
	turns []string
}

type item struct {
	Type             string                  `json:"type"`
	ID               string                  `json:"id"`
	Text             string                  `json:"text"`
	Content          []struct{ Text string } `json:"content"`
	Summary          []string                `json:"summary"`
	Command          string                  `json:"command"`
	Status           string                  `json:"status"`
	AggregatedOutput *string                 `json:"aggregatedOutput"`
	ExitCode         *int                    `json:"exitCode"`
	DurationMs       *int64                  `json:"durationMs"`
	Changes          []struct {
		Path string `json:"path"`
		Diff string `json:"diff"`
	} `json:"changes"`
	Server    string          `json:"server"`
	Tool      string          `json:"tool"`
	Arguments json.RawMessage `json:"arguments"`
	Query     string          `json:"query"`
	// A subAgentActivity's: the sub-agent started or completed, its thread and where it sits, as /root/count_a.
	Kind          string `json:"kind"`
	AgentThreadID string `json:"agentThreadId"`
	AgentPath     string `json:"agentPath"`
	Model         string `json:"model"`
	Result        *struct {
		Content []struct{ Text string } `json:"content"`
	} `json:"result"`
	Error *struct {
		Message string `json:"message"`
	} `json:"error"`
}

type turn struct {
	ID         string `json:"id"`
	Items      []item `json:"items"`
	Status     string `json:"status"`
	DurationMs int64  `json:"durationMs"`
	Error      *struct {
		Message string `json:"message"`
		// Info is a CodexErrorInfo: a name, or an object keyed by one.
		Info json.RawMessage `json:"codexErrorInfo"`
	} `json:"error"`
}

var ResumeRetry = 500 * time.Millisecond

// MaxTurnPages caps how many turns/list pages a resume reads before it
// replays what it has.
var MaxTurnPages = 50

type resumed struct {
	Thread struct {
		ID    string  `json:"id"`
		Name  *string `json:"name"`
		Turns []turn  `json:"turns"`
	} `json:"thread"`
	TurnsBackwardsCursor *string `json:"turnsBackwardsCursor"`
	Model                string  `json:"model"`
	ReasoningEffort      string  `json:"reasoningEffort"`
}

// Open subscribes to a thread and replays its history. Resume fails until the
// thread has its first turn, so it retries until ctx ends.
func Open(ctx context.Context, sock, threadID, agentID string, sink Sink, b *broker.Broker, shown bool) (*Session, error) {
	s := NewSession(agentID, sink, b)
	s.Shown, s.beside = shown, true
	c, err := Dial(ctx, sock, s)
	if err != nil {
		s.cancel()
		return nil, err
	}
	for {
		res, err := c.Call(ctx, "thread/resume", map[string]any{"threadId": threadID})
		if err == nil {
			var r resumed
			json.Unmarshal(res, &r)
			s.follow(ctx, c, threadID, r)
			return s, nil
		}
		select {
		case <-ctx.Done():
			s.cancel()
			c.Close()
			return nil, err
		case <-time.After(ResumeRetry):
		}
	}
}

// NewSession is a Session for agentID that has no thread yet: it holds the
// messages that come before Replay.
func NewSession(agentID string, sink Sink, b *broker.Broker) *Session {
	ctx, cancel := context.WithCancel(context.Background())
	return &Session{agentID: agentID, sink: sink, broker: b, ctx: ctx, cancel: cancel,
		streamed: map[string]string{}, details: map[string]proto.ToolDetail{}, live: map[string]bool{},
		agents: map[string]string{}, said: map[string]string{}, kids: map[string][]turn{}}
}

// Replay follows the thread a thread/start or thread/resume on c returned in
// res, its history first, and returns its id.
func (s *Session) Replay(ctx context.Context, c *Client, res json.RawMessage) string {
	var r resumed
	json.Unmarshal(res, &r)
	s.follow(ctx, c, r.Thread.ID, r)
	return r.Thread.ID
}

func (s *Session) follow(ctx context.Context, c *Client, threadID string, r resumed) {
	s.c = c
	s.thread = threadID
	s.hydrate(ctx, threadID, &r)
	s.readAgents(ctx, r.Thread.Turns)
	s.replay(r)
}

// readAgents reads the history of each sub-agent turns spawned, and of
// those they spawned.
func (s *Session) readAgents(ctx context.Context, turns []turn) {
	for _, t := range turns {
		for _, it := range t.Items {
			if it.Type != "subAgentActivity" || it.Kind != "started" {
				continue
			}
			res, err := s.c.Call(ctx, "thread/read", map[string]any{"threadId": it.AgentThreadID, "includeTurns": true})
			if err != nil {
				log.Printf("codex %s: read sub-agent: %v", it.AgentThreadID, err)
				continue
			}
			var r resumed
			json.Unmarshal(res, &r)
			s.kids[it.AgentThreadID] = r.Thread.Turns
			s.readAgents(ctx, r.Thread.Turns)
		}
	}
}

// hydrate puts the turns a paginated resume left out before r's own, oldest
// first. A page includes the turn its cursor names; r's copy of it wins.
func (s *Session) hydrate(ctx context.Context, threadID string, r *resumed) {
	cursor := r.TurnsBackwardsCursor
	var older []turn
	for page := 0; cursor != nil; page++ {
		if page == MaxTurnPages {
			log.Printf("codex %s: history stops after %d pages", threadID, page)
			break
		}
		res, err := s.c.Call(ctx, "thread/turns/list", map[string]any{"threadId": threadID, "cursor": *cursor, "sortDirection": "desc", "itemsView": "full"})
		if err != nil {
			log.Printf("codex %s: turns/list: %v", threadID, err)
			break
		}
		var p struct {
			Data       []turn  `json:"data"`
			NextCursor *string `json:"nextCursor"`
		}
		json.Unmarshal(res, &p)
		older = append(older, p.Data...)
		cursor = p.NextCursor
	}
	slices.Reverse(older)
	for _, t := range r.Thread.Turns {
		older = slices.DeleteFunc(older, func(o turn) bool { return o.ID == t.ID })
	}
	r.Thread.Turns = append(older, r.Thread.Turns...)
}

func (s *Session) replay(r resumed) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if r.Thread.Name != nil {
		s.sink.SetTitle(*r.Thread.Name)
	}
	if r.Model != "" {
		s.sink.SetModel(r.Model)
	}
	if r.ReasoningEffort != "" {
		s.sink.SetEffort(r.ReasoningEffort)
	}
	s.turns = s.turns[:0]
	for _, t := range r.Thread.Turns {
		s.turns = append(s.turns, t.ID)
	}
	if s.Shown {
		s.reconcile(r.Thread.Turns)
	} else {
		for _, t := range r.Thread.Turns {
			s.turning, s.begun = true, false
			s.replayItems(t, "")
			if t.Status != "inProgress" {
				s.turnDone(t, false)
			}
			s.midTurn = t.Status == "inProgress"
		}
	}
	s.turning, s.begun = false, false
	if n := len(r.Thread.Turns); n > 0 && r.Thread.Turns[n-1].Status == "inProgress" {
		s.turning, s.begun = true, len(r.Thread.Turns[n-1].Items) > 0
	}
	for _, f := range s.queued {
		f()
	}
	s.queued = nil
	s.kids = nil
	s.ready = true
}

func (s *Session) replayItems(t turn, parent string) {
	for _, it := range t.Items {
		s.started(it, parent)
		if settled(it, t) {
			s.completed(it, parent)
		}
	}
}

// reconcile settles the calls the agent shows running, which a thread it
// already shows replays none of: those the thread ended while pocketd wasn't
// following end now, and the rest when codex says so.
func (s *Session) reconcile(turns []turn) {
	running := map[string]bool{}
	for _, id := range s.sink.Running() {
		running[id] = true
	}
	for _, t := range turns {
		for _, it := range t.Items {
			switch it.Type {
			case "commandExecution", "fileChange", "mcpToolCall", "webSearch":
			default:
				continue
			}
			if !running[it.ID] {
				continue
			}
			_, s.details[it.ID] = tool(it)
			if settled(it, t) {
				s.completed(it, "")
			}
		}
	}
}

func settled(it item, t turn) bool {
	return it.Status != "inProgress" || t.Status == "interrupted" || t.Status == "failed"
}

// run applies live messages in order, holding them back until replay is done.
func (s *Session) run(f func()) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !s.ready {
		s.queued = append(s.queued, f)
		return
	}
	f()
}

func (s *Session) Notify(method string, params json.RawMessage) {
	var p struct {
		ThreadID   string          `json:"threadId"`
		Item       item            `json:"item"`
		Turn       turn            `json:"turn"`
		ItemID     string          `json:"itemId"`
		Delta      string          `json:"delta"`
		ThreadName *string         `json:"threadName"`
		RequestID  json.RawMessage `json:"requestId"`
		TokenUsage struct {
			Last struct {
				TotalTokens int64 `json:"totalTokens"`
			} `json:"last"`
			ModelContextWindow int64 `json:"modelContextWindow"`
		} `json:"tokenUsage"`
	}
	if json.Unmarshal(params, &p) != nil {
		return
	}
	s.run(func() {
		// An approval a sub-agent asked for is the chat's card, whichever thread resolves it.
		if p.ThreadID != "" && p.ThreadID != s.thread && method != "serverRequest/resolved" {
			s.agent(p.ThreadID, method, p.Item, p.Turn, p.TokenUsage.Last.TotalTokens)
			return
		}
		switch method {
		case "item/started":
			s.live[p.Item.ID] = true
			s.started(p.Item, "")
		case "item/completed":
			s.completed(p.Item, "")
			delete(s.live, p.Item.ID)
		case "item/agentMessage/delta":
			if s.midTurn && !s.live[p.ItemID] {
				return
			}
			text, held := fileLinks(s.streamed[p.ItemID] + p.Delta)
			s.streamed[p.ItemID] = held
			if text != "" {
				s.sink.Apply(timeline.Event{Kind: "assistant_text", Text: text})
			}
		case "turn/started":
			s.turning, s.begun = true, false
			if p.Turn.ID != "" && !slices.Contains(s.turns, p.Turn.ID) {
				s.turns = append(s.turns, p.Turn.ID)
			}
		case "turn/completed":
			s.midTurn = false
			s.turning, s.begun = false, false
			s.turnDone(p.Turn, true)
		case "thread/name/updated":
			if p.ThreadName != nil {
				s.sink.SetTitle(*p.ThreadName)
			}
		case "thread/tokenUsage/updated":
			s.sink.SetTokens(p.TokenUsage.Last.TotalTokens, p.TokenUsage.ModelContextWindow)
		case "serverRequest/resolved":
			s.broker.Dismiss(s.key(p.RequestID), "allow")
		}
	})
}

// agent applies what a sub-agent's thread sends under the call that spawned
// it. Its messages show whole once complete; another thread's are not this chat's.
func (s *Session) agent(thread, method string, it item, t turn, tokens int64) {
	call, ok := s.agents[thread]
	if !ok {
		return
	}
	switch method {
	case "item/started":
		s.started(it, call)
	case "item/completed":
		s.completed(it, call)
	case "thread/tokenUsage/updated":
		s.sink.Apply(timeline.Event{Kind: "tool_tokens", ToolUseID: call, Tokens: tokens})
	case "turn/completed":
		var failure string
		if t.Error != nil {
			failure = t.Error.Message
		}
		s.ended(thread, t.Status == "completed", failure)
	}
}

// ended ends the call that spawned the sub-agent on thread, once: its own turn
// and its parent's record of it both say so, and only the record is in history.
// Its report is its last message, else what it failed with.
func (s *Session) ended(thread string, ok bool, failure string) {
	call, open := s.agents[thread]
	if !open {
		return
	}
	delete(s.agents, thread)
	e := timeline.Event{Kind: "tool_end", ToolUseID: call, OK: ok}
	if report, said := s.said[call]; said {
		e.Output = &report
		delete(s.said, call)
	} else if failure != "" {
		e.Output = &failure
	}
	s.sink.Apply(e)
}

// apply tags e with the call that spawned the sub-agent it comes from, if any.
func (s *Session) apply(parent string, e timeline.Event) {
	e.ParentToolUseID = parent
	s.sink.Apply(e)
}

func (s *Session) started(it item, parent string) {
	begun := s.begun
	if parent == "" && s.turning {
		s.begun = true
	}
	switch it.Type {
	case "subAgentActivity":
		switch it.Kind {
		case "started":
			s.agents[it.AgentThreadID] = it.ID
			name := it.AgentPath[strings.LastIndex(it.AgentPath, "/")+1:]
			s.apply(parent, timeline.Event{Kind: "tool_start", ToolUseID: it.ID, Name: "spawn_agent", Detail: &proto.ToolDetail{Kind: "task", Description: name, Model: it.Model}})
			// A sub-agent runs apart from the turn that spawned it, which may end first.
			s.sink.Apply(timeline.Event{Kind: "tool_background", ToolUseID: it.ID})
			for _, t := range s.kids[it.AgentThreadID] {
				s.replayItems(t, it.ID)
			}
		case "completed", "interrupted":
			s.ended(it.AgentThreadID, it.Kind == "completed", "")
		}
	case "userMessage":
		var parts []string
		for _, c := range it.Content {
			// A skill's part has no text.
			if c.Text != "" {
				parts = append(parts, c.Text)
			}
		}
		e := timeline.Event{Kind: "user", Text: strings.Join(parts, "\n")}
		if parent == "" {
			e.Steer = begun
		}
		s.apply(parent, e)
	case "commandExecution", "fileChange", "mcpToolCall", "webSearch":
		name, detail := tool(it)
		s.details[it.ID] = detail
		s.apply(parent, timeline.Event{Kind: "tool_start", ToolUseID: it.ID, Name: name, Detail: &detail})
	}
}

func (s *Session) completed(it item, parent string) {
	if parent == "" && s.turning {
		s.begun = true
	}
	switch it.Type {
	case "agentMessage":
		if parent != "" {
			text, held := fileLinks(it.Text)
			s.said[parent] = text + held
		}
		if _, streamed := s.streamed[it.ID]; !streamed {
			text, held := fileLinks(it.Text)
			s.apply(parent, timeline.Event{Kind: "assistant_text", Text: text + held})
		}
		s.release(it.ID)
	case "reasoning":
		if text := strings.Join(it.Summary, "\n"); text != "" {
			s.apply(parent, timeline.Event{Kind: "thinking", Text: text})
		}
	case "plan":
		s.apply(parent, timeline.Event{Kind: "tool_start", ToolUseID: it.ID, Name: "ExitPlanMode", Input: mustJSON(map[string]string{"plan": it.Text})})
	case "contextCompaction":
		s.apply(parent, timeline.Event{Kind: "compacted", Trigger: "manual"})
	default:
		if _, open := s.details[it.ID]; !open {
			return
		}
		ok := it.Status == "completed" && (it.ExitCode == nil || *it.ExitCode == 0)
		e := timeline.Event{Kind: "tool_end", ToolUseID: it.ID, OK: ok, Output: output(it)}
		if it.DurationMs != nil {
			e.DurationMs = *it.DurationMs
		}
		s.apply(parent, e)
		delete(s.details, it.ID)
	}
}

// output is what a tool printed, or the text an MCP tool replied with.
func output(it item) *string {
	if it.Error != nil {
		return &it.Error.Message
	}
	if it.Result == nil {
		return it.AggregatedOutput
	}
	var parts []string
	for _, c := range it.Result.Content {
		if c.Text != "" {
			parts = append(parts, c.Text)
		}
	}
	text := strings.Join(parts, "\n")
	return &text
}

// release shows what a streamed message still held back, as nothing more of it comes.
func (s *Session) release(id string) {
	if held := s.streamed[id]; held != "" {
		s.sink.Apply(timeline.Event{Kind: "assistant_text", Text: held})
	}
	delete(s.streamed, id)
}

// sandboxLinks are the starts of the links Codex writes to a file it made, [text](sandbox:/path), with what clients can
// open in their place: the path itself.
var sandboxLinks = [][2]string{{"](sandbox:/", "](/"}, {"](<sandbox:/", "](</"}}

// fileLinks is text with its sandbox: links naming the file. held is its end, kept back when it may be the start of one.
func fileLinks(text string) (shown, held string) {
	for _, l := range sandboxLinks {
		text = strings.ReplaceAll(text, l[0], l[1])
		for n := min(len(l[0])-1, len(text)); n > len(held); n-- {
			if strings.HasSuffix(text, l[0][:n]) {
				held = l[0][:n]
			}
		}
	}
	return text[:len(text)-len(held)], held
}

// turnDone ends turn t, live when it ended just now rather than in a replay.
func (s *Session) turnDone(t turn, live bool) {
	// An interrupted message never completes.
	for id := range s.streamed {
		s.release(id)
	}
	e := timeline.Event{Kind: "result", OK: t.Status == "completed", DurationMs: t.DurationMs}
	if t.Error != nil {
		e.Error = t.Error.Message
		e.Limit = live && bytes.Contains(t.Error.Info, []byte("usageLimitExceeded"))
	} else if t.Status == "interrupted" {
		e.Error = "interrupted"
	}
	s.sink.Apply(e)
}

func tool(it item) (string, proto.ToolDetail) {
	switch it.Type {
	case "commandExecution":
		return "shell", proto.ToolDetail{Kind: "shell", Command: it.Command}
	case "fileChange":
		d := proto.ToolDetail{Kind: "edit"}
		if len(it.Changes) > 0 {
			d.Path = it.Changes[0].Path
			d.Diff = timeline.ParseUnified(it.Changes[0].Diff)
		}
		return "apply_patch", d
	case "mcpToolCall":
		name := it.Server + "." + it.Tool
		return name, proto.ToolDetail{Kind: "other", Name: name, Input: it.Arguments}
	default:
		return "web_search", proto.ToolDetail{Kind: "search", Query: it.Query}
	}
}

func (s *Session) key(requestID json.RawMessage) string {
	return s.agentID + "\x00" + string(requestID)
}

// Request answers what codex asks. It asks on its own goroutine because the
// broker blocks until someone decides.
func (s *Session) Request(id json.RawMessage, method string, params json.RawMessage) {
	var p struct {
		ItemID  string `json:"itemId"`
		Command string `json:"command"`
	}
	json.Unmarshal(params, &p)
	s.run(func() {
		switch method {
		case "item/commandExecution/requestApproval":
			go s.ask(id, "shell", proto.ToolDetail{Kind: "shell", Command: p.Command}, decision("accept"), decision("decline"))
		case "item/fileChange/requestApproval":
			go s.ask(id, "apply_patch", s.details[p.ItemID], decision("accept"), decision("decline"))
		case "item/tool/requestUserInput":
			go s.question(id, params)
		case "mcpServer/elicitation/request":
			go s.elicit(id, params)
		case "item/permissions/requestApproval":
			go s.permissions(id, params)
		default:
			// Beside the TUI, the TUI answers what pocketd doesn't know.
			if !s.beside {
				log.Printf("codex %s: refused %s", s.thread, method)
				s.c.Refuse(id, method+" is not supported")
			}
		}
	})
}

func decision(d string) map[string]string { return map[string]string{"decision": d} }

// ownServers are the MCP servers orchhost's CodexConfig gives a chat:
// pocketd's own, whose tools run unasked, as Claude's --allowedTools lets them.
// The anywhere pair is what sessions configured before the rename still ask through.
var ownServers = []string{"zoes", "zoes-direct", "anywhere", "anywhere-direct"}

// elicitation is codex's mcpServer/elicitation/request. Codex asks before
// an MCP tool call with a form of no fields, whose _meta names the tool.
type elicitation struct {
	ServerName      string `json:"serverName"`
	Mode            string `json:"mode"`
	Message         string `json:"message"`
	RequestedSchema struct {
		Properties map[string]json.RawMessage `json:"properties"`
	} `json:"requestedSchema"`
	Meta struct {
		Tool   string          `json:"tool_name"`
		Params json.RawMessage `json:"tool_params"`
	} `json:"_meta"`
}

// elicit asks a yes or no as before a tool call in the timeline. A form
// that wants answers, or a link, has no card, so a chat declines it.
func (s *Session) elicit(id json.RawMessage, params json.RawMessage) {
	var e elicitation
	json.Unmarshal(params, &e)
	accept, decline := map[string]any{"action": "accept", "content": map[string]any{}}, map[string]any{"action": "decline"}
	switch {
	case !s.beside && slices.Contains(ownServers, e.ServerName):
		s.c.Reply(id, accept)
	case e.Mode == "form" && len(e.RequestedSchema.Properties) == 0:
		name, input := e.ServerName, e.Meta.Params
		if e.Meta.Tool != "" {
			name += "." + e.Meta.Tool
		}
		if input == nil {
			input = mustJSON(map[string]string{"message": e.Message})
		}
		s.ask(id, name, proto.ToolDetail{Kind: "other", Name: name, Input: input}, accept, decline)
	case !s.beside:
		log.Printf("codex %s: declined a %s elicitation from %s", s.thread, e.Mode, e.ServerName)
		s.c.Reply(id, decline)
	}
}

// permissions asks for the sandbox permissions codex wants; granting none declines.
func (s *Session) permissions(id json.RawMessage, params json.RawMessage) {
	var p struct {
		Permissions json.RawMessage `json:"permissions"`
	}
	json.Unmarshal(params, &p)
	s.ask(id, "permissions", proto.ToolDetail{Kind: "other", Name: "permissions", Input: p.Permissions},
		map[string]any{"permissions": p.Permissions}, map[string]any{"permissions": map[string]any{}})
}

// userInput is codex's item/tool/requestUserInput.
type userInput struct {
	Questions []struct {
		ID       string `json:"id"`
		Header   string `json:"header"`
		Question string `json:"question"`
		Options  []struct {
			Label       string `json:"label"`
			Description string `json:"description"`
		} `json:"options"`
	} `json:"questions"`
}

// question asks codex's questions as Claude's AskUserQuestion, which the chat
// has a card for, and answers in codex's terms: answers by question id.
func (s *Session) question(id json.RawMessage, params json.RawMessage) {
	var in userInput
	json.Unmarshal(params, &in)
	type option struct {
		Label       string `json:"label"`
		Description string `json:"description,omitempty"`
	}
	type asked struct {
		Question    string   `json:"question"`
		Header      string   `json:"header,omitempty"`
		Options     []option `json:"options"`
		MultiSelect bool     `json:"multiSelect"`
	}
	qs := make([]asked, len(in.Questions))
	for i, q := range in.Questions {
		qs[i] = asked{Question: q.Question, Header: q.Header, Options: []option{}}
		for _, o := range q.Options {
			qs[i].Options = append(qs[i].Options, option{o.Label, o.Description})
		}
	}
	input, _ := json.Marshal(map[string]any{"questions": qs})
	a := s.broker.Ask(s.ctx, proto.PermissionRequest{AgentID: s.agentID, ToolName: "AskUserQuestion", Detail: timeline.Detail("AskUserQuestion", input)}, s.key(id))
	answers := map[string]any{}
	if a.Decision == "allow" {
		for _, q := range in.Questions {
			if v, ok := a.Answers[q.Question]; ok && v != "" {
				answers[q.ID] = map[string][]string{"answers": {v}}
			}
		}
	}
	s.c.Reply(id, map[string]any{"answers": answers})
}

func (s *Session) ask(id json.RawMessage, name string, detail proto.ToolDetail, allow, deny any) {
	switch s.broker.Ask(s.ctx, proto.PermissionRequest{AgentID: s.agentID, ToolName: name, Detail: detail}, s.key(id)).Decision {
	case "allow":
		s.c.Reply(id, allow)
	case "deny":
		s.c.Reply(id, deny)
	}
}

func (s *Session) Done() <-chan struct{} { return s.c.Done() }

func (s *Session) Close() {
	s.cancel()
	s.c.Close()
}

func mustJSON(v any) json.RawMessage {
	raw, _ := json.Marshal(v)
	return raw
}

// Turns are the ids of the thread's turns, oldest first, as far back as its resume read.
func (s *Session) Turns() []string {
	s.mu.Lock()
	defer s.mu.Unlock()
	return slices.Clone(s.turns)
}

// Reverted drops turn and every later one, as thread/revert did.
func (s *Session) Reverted(turn string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if i := slices.Index(s.turns, turn); i >= 0 {
		s.turns = s.turns[:i]
	}
}
