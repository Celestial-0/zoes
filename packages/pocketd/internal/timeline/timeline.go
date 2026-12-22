// Package timeline folds provider events into the items the phone shows.
package timeline

import (
	"encoding/json"
	"net/url"
	"reflect"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/ast"
	"github.com/yuin/goldmark/extension"
	gmtext "github.com/yuin/goldmark/text"
	"github.com/yuin/goldmark/util"

	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

type Event struct {
	ContextChange *proto.ContextChange
	Origin        string
	Kind          string // delivery, user, user_images, assistant_text, thinking, assistant_draft, thinking_draft, tool_start, tool_model, tool_tokens, tool_background, tool_resumed, tool_end, result, retried, notice, compacted, error
	Text          string
	ToolUseID     string
	Name          string
	Input         json.RawMessage
	Detail        *proto.ToolDetail // set by providers that build it themselves (Codex)
	OK            bool
	Output        *string
	DurationMs    int64
	Error         string
	Trigger       string
	Usage         *proto.TurnUsage
	// Tokens is the context a sub-agent last answered from, on a tool_tokens.
	Tokens int64
	// ParentToolUseID tags a sub-agent's event with the tool call that spawned it.
	ParentToolUseID string
	// TaskID names a call sent to the background, for the calls that later read or stop it.
	// On a tool_end or tool_background without ToolUseID it names the call.
	TaskID string
	// Draft names the streamed block a draft's text belongs to.
	Draft string
	// Delivery is a delivery's: what pocketd told the session about its delegated children.
	Delivery *proto.Delivery
	// HostLink is a host_link's: the card asking the user to link a host.
	HostLink *proto.HostLink
	// Switch is a notice's: the harness switch it tells of.
	Switch *proto.HarnessSwitch

	ConnectorRequest *proto.ConnectorRequest
	File             *proto.SentFile
	Ask              *proto.Ask
	Handoff          *proto.Handoff
	// Via is a report's: the bot that sent it.
	Via *proto.Via
	// Limit marks a result that the account's usage limit ended.
	Limit bool
	// Run is the workflow run a Workflow call's tool_background launched.
	Run string
	// Detached marks a tool_background no turn waits for: its end takes no turn of the agent's, or may never come.
	Detached bool
	// Steer marks a user item the agent took into the turn under way, which goes on with the calls it left open.
	Steer bool
}

// SwitchNotice is what a bot's Home chat says first after its owner moved it from harness from to harness to, both
// provider ids: the marker, and its words for a client that doesn't read it.
func SwitchNotice(from, to string) Event {
	name := func(id string) string {
		if p := providers.Get(id); p != nil {
			return p.Name
		}
		return id
	}
	return Event{Kind: "notice", Text: "Switched from " + name(from) + " to " + name(to), Switch: &proto.HarnessSwitch{From: from, To: to}}
}

type Timeline struct {
	// Only Apply writes to the builder, under mu. Published strings keep
	// their original length and bytes, even as the current draft grows.
	growing  strings.Builder
	mu       sync.Mutex
	items    []proto.Item
	preview  *contextCache
	epoch    int64
	seq      int64
	resets   int64 // Clears and cuts so far, so a client knows to drop what it holds
	cut      bool  // the last reset was a Cut, not a Clear
	tools    map[string]int
	openText int
	folded   map[string]bool
	// lasting holds the calls that run on in the background past their turn.
	lasting map[string]bool
	// detached holds the lasting calls no turn waits for.
	detached map[string]bool
	// tasks maps a background call's task id to its index in items.
	tasks map[string]int
	// expected maps a message pocketd is sending the agent to the origins of its copies in flight, oldest first, until their user items show.
	expected map[string][]mark
	// stopper is who asked the turn under way to stop, until its result shows; early when its user item hadn't shown.
	stopper string
	early   bool
	// drafts holds, per kind, the items Claude's stream opened that its transcript hasn't written yet, oldest first.
	drafts map[string][]int
	// draft names the streamed block each open draft item grows from.
	draft map[int]string
	// claudeTasks is the list Claude's TaskCreate and TaskUpdate keep, oldest first.
	claudeTasks []proto.TaskItem
	// taskCalls holds the TaskCreate and TaskUpdate calls waiting on their result, which names a new task's id.
	taskCalls map[string]Event
	// A clear or a cut through a handoff invalidates previous provider sessions.
	handoffEpoch int64
}

func New() *Timeline {
	t := &Timeline{}
	t.reset()
	t.forget()
	return t
}

func (t *Timeline) forget() {
	t.lasting = map[string]bool{}
	t.detached = map[string]bool{}
	t.tasks = map[string]int{}
	t.claudeTasks = nil
	t.taskCalls = map[string]Event{}
	t.closeDrafts()
}

// closeDrafts stops waiting for the transcript to write the open drafts; a draft it never writes, as thinking it
// keeps to itself, stays as it streamed.
func (t *Timeline) closeDrafts() {
	t.drafts = map[string][]int{}
	t.draft = map[int]string{}
}

func (t *Timeline) reset() {
	t.growing.Reset()
	t.tools = map[string]int{}
	t.folded = map[string]bool{}
	t.openText = -1
	t.preview = nil
}

// StartEpoch keeps a new run from merging into text or tools left open by the last one.
func (t *Timeline) StartEpoch() int64 {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.epoch++
	running := t.tools
	t.reset()
	// A background call and its sub-agent's tools outlive the turn that spawned them.
	for id, n := range running {
		if t.items[n].ParentToolUseID != "" || t.lasting[id] {
			t.tools[id] = n
		}
	}
	return t.epoch
}

// Clear drops a finished conversation. seq keeps counting so a phone's sinceSeq never matches a new item.
func (t *Timeline) Clear() {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.items = nil
	t.epoch++
	t.resets++
	t.handoffEpoch++
	t.cut = false
	t.reset()
	t.forget()
}

// Cut drops the conversation from the item at seq on, as a rewind takes it back to before that item. seq keeps
// counting, and clients drop what they hold, as after a Clear.
func (t *Timeline) Cut(seq int64) {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.crossesHandoff(seq) {
		t.handoffEpoch++
	}
	t.items = slices.DeleteFunc(t.items, func(it proto.Item) bool { return it.Seq >= seq })
	t.epoch++
	t.resets++
	t.cut = true
	t.reset()
	t.forget()
	for _, it := range t.items {
		if it.Kind == "tasks" && (len(it.Tasks) == 0 || it.Tasks[0].ID != "") {
			t.claudeTasks = slices.Clone(it.Tasks)
		}
	}
}

// Item is the item at seq, and whether the timeline holds it.
func (t *Timeline) Item(seq int64) (proto.Item, bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	i := slices.IndexFunc(t.items, func(it proto.Item) bool { return it.Seq == seq })
	if i < 0 {
		return proto.Item{}, false
	}
	return t.items[i], true
}

// WasCut is whether the last reset was a Cut, which keeps the items before the rewound prompt.
func (t *Timeline) WasCut() bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.cut
}

func (t *Timeline) Resets() int64 {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.resets
}

// Continue picks up a timeline from the image before an upgrade: a new
// epoch so phones refetch, and seq past every item they hold.
func (t *Timeline) Continue(epoch, seq int64) {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.epoch, t.seq = epoch+1, seq
}

// Load takes the items a restart kept, oldest first, under their ids: seq
// goes on past them, and a new epoch has phones refetch.
func (t *Timeline) Load(items []proto.Item) {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.growing.Reset()
	t.items = slices.Clone(items)
	t.preview = nil
	for i, it := range items {
		t.seq = max(t.seq, it.Seq)
		if it.Kind == "tool" && it.Call != nil && it.Call.Status == "running" {
			t.tools[it.Call.ToolUseID] = i
		}
		// A TodoWrite card has no ids and leaves Claude's list alone, as it does live.
		if it.Kind == "tasks" && (len(it.Tasks) == 0 || it.Tasks[0].ID != "") {
			t.claudeTasks = slices.Clone(it.Tasks)
		}
	}
	t.epoch++
}

// Unseen returns a filter for a replay of what one call's sub-agents wrote,
// given shown, the items a restored timeline holds under that call: it drops
// the replay's events up to the first that adds or changes an item past
// shown, and keeps everything from there. An event that changes no item waits
// to go out with the next one that does.
func Unseen(shown []proto.Item) func([]Event) []Event {
	shown = joined(shown)
	scratch, past := New(), false
	var held []Event
	return func(events []Event) []Event {
		if past {
			return events
		}
		for i, e := range events {
			it, changed := scratch.Apply(e, 0)
			if !changed {
				held = append(held, e)
				continue
			}
			if n := int(it.Seq) - 1; n < len(shown) && holds(shown[n], it) {
				held = nil
				continue
			}
			past = true
			return append(held, events[i:]...)
		}
		return nil
	}
}

// joined is items with each run of texts of one kind as one item, as a replay of them alone merges them: the
// timeline they were shown in kept them apart around another call's items.
func joined(items []proto.Item) []proto.Item {
	var out []proto.Item
	for _, it := range items {
		if n := len(out) - 1; n >= 0 && out[n].Kind == it.Kind && (it.Kind == "assistant" || it.Kind == "thinking") {
			out[n].Text += it.Text
			continue
		}
		out = append(out, it)
	}
	return out
}

// holds is whether stored, an item a timeline shows, already holds it, the same item as a replay has it so far.
func holds(stored, it proto.Item) bool {
	// An older pocketd stored a note to the user as thinking.
	note := stored.Kind == "thinking" && it.Kind == "assistant"
	if (stored.Kind != it.Kind && !note) || !strings.HasPrefix(stored.Text, it.Text) || (stored.Call == nil) != (it.Call == nil) {
		return false
	}
	return it.Call == nil || stored.Call.ToolUseID == it.Call.ToolUseID && (it.Call.Status == "running" || it.Call.Status == stored.Call.Status)
}

// Background is what a timeline knows of its background calls beyond its items, by tool use id, for an upgrade to
// carry: the store keeps neither a call's task nor whether it runs on.
type Background struct {
	Tasks    map[string]string `json:"tasks,omitempty"`
	Lasting  []string          `json:"lasting,omitempty"`
	Detached []string          `json:"detached,omitempty"`
}

func (t *Timeline) Background() Background {
	t.mu.Lock()
	defer t.mu.Unlock()
	var b Background
	for task, n := range t.tasks {
		if b.Tasks == nil {
			b.Tasks = map[string]string{}
		}
		b.Tasks[task] = t.items[n].Call.ToolUseID
	}
	for id := range t.lasting {
		b.Lasting = append(b.Lasting, id)
		if t.detached[id] {
			b.Detached = append(b.Detached, id)
		}
	}
	return b
}

// Adopt takes the background calls an upgrade carried over the items Load took.
func (t *Timeline) Adopt(b Background) {
	t.mu.Lock()
	defer t.mu.Unlock()
	at := map[string]int{}
	for n, it := range t.items {
		if it.Call != nil {
			at[it.Call.ToolUseID] = n
		}
	}
	for task, id := range b.Tasks {
		if n, ok := at[id]; ok {
			t.tasks[task] = n
		}
	}
	for _, id := range b.Lasting {
		if _, ok := t.tools[id]; ok {
			t.lasting[id] = true
		}
	}
	for _, id := range b.Detached {
		if t.lasting[id] {
			t.detached[id] = true
		}
	}
}

func (t *Timeline) State() (epoch, maxSeq int64) {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.epoch, t.seq
}

func (t *Timeline) append(it proto.Item, parent string, ts int64) proto.Item {
	t.seq++
	it.ID, it.Seq, it.Ts, it.ParentToolUseID = "i"+strconv.FormatInt(t.seq, 10), t.seq, ts, parent
	t.growing.Reset()
	t.items = append(t.items, it)
	t.openText = -1
	return it
}

// last is the newest item outside sub-agents, skipping compactions.
func (t *Timeline) last() proto.Item {
	if n := t.lastAt(); n >= 0 {
		return t.items[n]
	}
	return proto.Item{}
}

func (t *Timeline) lastAt() int {
	return t.lastBefore(len(t.items))
}

func (t *Timeline) lastBefore(end int) int {
	for i := end - 1; i >= 0; i-- {
		if it := t.items[i]; it.ParentToolUseID == "" && it.Kind != "compact" {
			return i
		}
	}
	return -1
}

// Unanswered says whether the newest prompt has nothing after it yet.
func (t *Timeline) Unanswered() bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.last().Kind == "user"
}

// mark is who wrote a message pocketd is sending: its origin, and for a hand-off the bot that handed it over.
type mark struct {
	origin, from string
	via          *proto.Via
	note         *Note
}

// Note is what the owner's message to a bot shows as, apart from what the agent was sent: its words alone, what they
// reply to, and their files.
type Note struct {
	Text    string
	ReplyTo *proto.ReplyTo
	Files   []proto.ItemFile
}

// ExpectNote has the next user item that will say text show as n.
func (t *Timeline) ExpectNote(text string, n Note) {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.expect(text, mark{note: &n})
}

// StoppedBy notes who asked the turn under way to stop (proto.StoppedByOwner, or a bot's id), so its result says so;
// early is a turn whose user item may still show.
func (t *Timeline) StoppedBy(by string, early bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	// An agent says it is working before its transcript shows the prompt.
	t.stopper, t.early = by, early || t.promptUnseen()
}

// promptUnseen says the newest turn in the timeline has ended, so the one under way has shown no prompt.
func (t *Timeline) promptUnseen() bool {
	for i := len(t.items) - 1; i >= 0; i-- {
		if it := t.items[i]; it.ParentToolUseID == "" && (it.Kind == "user" || it.Kind == "result") {
			return it.Kind == "result"
		}
	}
	return true
}

func (t *Timeline) takeStopper() *proto.Stopped {
	if t.stopper == "" {
		return nil
	}
	s := &proto.Stopped{By: t.stopper}
	t.stopper = ""
	return s
}

// Expect marks the next user item that will say text as pocketd's own, of origin. An empty origin takes the newest mark back.
func (t *Timeline) Expect(text, origin string) { t.ExpectFrom(text, origin, "", nil) }

// ExpectFrom is Expect for a message another bot (from, and via for its client) wrote, as a hand-off's turn.
func (t *Timeline) ExpectFrom(text, origin, from string, via *proto.Via) {
	t.mu.Lock()
	defer t.mu.Unlock()
	if origin == "" {
		text = strings.TrimSpace(text)
		t.unexpect(text, len(t.expected[text])-1)
		return
	}
	t.expect(text, mark{origin: origin, from: from, via: via})
}

func (t *Timeline) expect(text string, m mark) {
	if t.expected == nil {
		t.expected = map[string][]mark{}
	}
	text = strings.TrimSpace(text)
	t.expected[text] = append(t.expected[text], m)
}

// Origin is the origin the next user item saying text will carry: the oldest mark Expect left for it, "" for the
// owner's own prompt. It takes no mark back.
func (t *Timeline) Origin(text string) string {
	t.mu.Lock()
	defer t.mu.Unlock()
	if marks := t.expected[strings.TrimSpace(text)]; len(marks) > 0 {
		return marks[0].origin
	}
	return ""
}

func (t *Timeline) unexpect(text string, i int) {
	marks := t.expected[text]
	if i < 0 || i >= len(marks) {
		return
	}
	if marks = slices.Delete(marks, i, i+1); len(marks) == 0 {
		delete(t.expected, text)
	} else {
		t.expected[text] = marks
	}
}

// extendText appends without copying the entire prefix on every delta.
// Switching between draft blocks, including those of a subagent, may
// require reseeding the builder. Reset never overwrites a published string.
func (t *Timeline) extendText(index int, delta string) proto.Item {
	it := &t.items[index]
	if t.growing.String() != it.Text {
		t.growing.Reset()
		t.growing.Grow(len(it.Text) + len(delta))
		t.growing.WriteString(it.Text)
	}
	t.growing.WriteString(delta)
	it.Text = t.growing.String()
	return *it
}

// Apply returns the new or changed item, or false when nothing visible changed.
func (t *Timeline) Apply(e Event, ts int64) (proto.Item, bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	// Streaming text and tool updates can change a block without changing seq.
	t.preview = nil
	switch e.Kind {
	case "user":
		said := strings.TrimSpace(e.Text)
		var m mark
		if marks := t.expected[said]; len(marks) > 0 {
			m = marks[0]
		}
		t.unexpect(said, 0)
		if proto.IsBotKickoff(said) {
			return t.append(proto.Item{Kind: "notice", Text: "Bot created", Created: true}, e.ParentToolUseID, ts), true
		}
		if e.ParentToolUseID == "" && !e.Steer {
			if !t.early {
				t.stopper = ""
			}
			t.early = false
		}
		it := proto.Item{Kind: "user", Text: e.Text, Origin: m.origin, ContextChange: e.ContextChange, From: m.from, Via: m.via}
		if m.note != nil {
			it.Text, it.ReplyTo, it.Files = m.note.Text, m.note.ReplyTo, m.note.Files
		}
		return t.append(it, e.ParentToolUseID, ts), true

	case "user_images":
		// Claude writes the images right after their prompt, so any other item before them means that prompt showed nothing.
		n := t.lastAt()
		if n < 0 || t.items[n].Kind != "user" {
			return proto.Item{}, false
		}
		it := &t.items[n]
		it.Text = strings.TrimPrefix(it.Text+"\n\n"+e.Text, "\n\n")
		return *it, true

	case "assistant_draft", "thinking_draft":
		kind := textKind(strings.TrimSuffix(e.Kind, "_draft"))
		open := t.drafts[kind]
		if n := len(open); n > 0 && t.draft[open[n-1]] == e.Draft {
			return t.extendText(open[n-1], e.Text), true
		}
		it := t.append(proto.Item{Kind: kind, Text: e.Text}, "", ts)
		t.drafts[kind] = append(open, len(t.items)-1)
		t.draft[len(t.items)-1] = e.Draft
		return it, true

	case "assistant_text", "thinking":
		kind := textKind(e.Kind)
		// The transcript writes the blocks the stream drafted in the order it streamed them.
		if open := t.drafts[kind]; e.ParentToolUseID == "" && len(open) > 0 {
			n := open[0]
			t.drafts[kind] = open[1:]
			delete(t.draft, n)
			t.growing.Reset()
			t.items[n].Text = e.Text
			t.openText = -1
			return t.items[n], true
		}
		if t.openText >= 0 && t.items[t.openText].Kind == kind && t.items[t.openText].ParentToolUseID == e.ParentToolUseID {
			return t.extendText(t.openText, e.Text), true
		}
		it := t.append(proto.Item{Kind: kind, Text: e.Text}, e.ParentToolUseID, ts)
		t.openText = len(t.items) - 1
		return it, true

	case "tool_start":
		if e.Name == "TodoWrite" {
			if tasks, ok := taskItems(e.Input); ok {
				t.folded[e.ToolUseID] = true
				return t.append(proto.Item{Kind: "tasks", Tasks: tasks}, e.ParentToolUseID, ts), true
			}
		}
		if e.Name == "TaskCreate" || e.Name == "TaskUpdate" && t.claudeTask(e.Input) >= 0 {
			t.folded[e.ToolUseID] = true
			t.taskCalls[e.ToolUseID] = e
			return proto.Item{}, false
		}
		if e.Name == "ExitPlanMode" {
			if plan, ok := planText(e.Input); ok {
				t.folded[e.ToolUseID] = true
				return t.append(proto.Item{Kind: "plan", Text: plan}, e.ParentToolUseID, ts), true
			}
		}
		detail := Detail(e.Name, e.Input)
		if e.Detail != nil {
			detail = *e.Detail
		}
		if n, ok := t.tasks[taskOf(e.Name, e.Input)]; ok {
			if target := t.items[n].Call.Detail; target.Command != "" {
				detail = proto.ToolDetail{Kind: "shell", Command: target.Command}
			} else {
				detail.Description = target.Description
			}
		}
		it := t.append(proto.Item{Kind: "tool", Call: &proto.ToolCall{ToolUseID: e.ToolUseID, Name: e.Name, Detail: detail, Status: "running"}}, e.ParentToolUseID, ts)
		t.tools[e.ToolUseID] = len(t.items) - 1
		return it, true

	case "tool_model":
		n := t.call(e.ToolUseID)
		if n < 0 || t.items[n].Call.Detail.Kind != "task" || t.items[n].Call.Detail.Model == e.Name {
			return proto.Item{}, false
		}
		call := *t.items[n].Call
		call.Detail.Model = e.Name
		t.items[n].Call = &call
		return t.items[n], true

	case "tool_tokens":
		n := t.call(e.ToolUseID)
		if n < 0 || t.items[n].Call.Detail.Kind != "task" || t.items[n].Call.Detail.Tokens == e.Tokens {
			return proto.Item{}, false
		}
		call := *t.items[n].Call
		call.Detail.Tokens = e.Tokens
		t.items[n].Call = &call
		return t.items[n], true

	case "tool_background":
		if n, ok := t.tasks[e.TaskID]; ok {
			e.ToolUseID = t.items[n].Call.ToolUseID
		}
		n, ok := t.tools[e.ToolUseID]
		if !ok || t.items[n].Call.Status != "running" {
			return proto.Item{}, false
		}
		t.lasting[e.ToolUseID] = true
		t.detached[e.ToolUseID] = e.Detached
		if e.TaskID != "" {
			t.tasks[e.TaskID] = n
		}
		if e.Output == nil {
			return proto.Item{}, false
		}
		call := *t.items[n].Call
		out := clamp(after(call.Output, *e.Output))
		call.Output = &out
		t.items[n].Call = &call
		return t.items[n], true

	case "tool_resumed":
		n, ok := t.tasks[e.TaskID]
		if !ok || t.items[n].Call.Status == "running" {
			return proto.Item{}, false
		}
		call := *t.items[n].Call
		// What a failed run said no longer holds; a finished run's report stays above what the next run adds.
		if call.Status == "error" {
			call.Output = nil
		}
		call.Status, call.DurationMs = "running", nil
		t.items[n].Call = &call
		t.tools[call.ToolUseID] = n
		t.lasting[call.ToolUseID] = true
		return t.items[n], true

	case "tool_end":
		if call, ok := t.taskCalls[e.ToolUseID]; ok {
			delete(t.taskCalls, e.ToolUseID)
			if !e.OK || !t.applyTaskCall(call, e.Output) {
				return proto.Item{}, false
			}
			return t.appendClaudeTasks(e.ParentToolUseID, ts), true
		}
		// An agent's later run names the SendMessage that resumed it, so its task, not the call named, says which call ends.
		if n, ok := t.tasks[e.TaskID]; ok {
			named := e.ToolUseID != ""
			e.ToolUseID = t.items[n].Call.ToolUseID
			// Claude names a task again after its call ended for an agent's afterthought or a summary of the tasks a
			// session left; only a report the call lacks lands, or one from the run that followed its failure.
			if c := t.items[n].Call; !named && c.Status != "running" {
				if e.Output == nil || c.Output != nil && c.Status == "ok" {
					return proto.Item{}, false
				}
				call := *c
				out := clamp(*e.Output)
				call.Output = &out
				t.items[n].Call = &call
				return t.items[n], true
			}
		}
		n, ok := t.tools[e.ToolUseID]
		if t.folded[e.ToolUseID] || !ok {
			return proto.Item{}, false
		}
		delete(t.lasting, e.ToolUseID)
		delete(t.detached, e.ToolUseID)
		call := *t.items[n].Call
		running := call.Status == "running"
		call.Status = "error"
		if e.OK {
			call.Status = "ok"
		}
		d := ts - t.items[n].Ts
		call.DurationMs = &d
		if e.Output != nil {
			out := *e.Output
			// Only a call in the background holds output while it runs, what its agent said before it ended.
			if running {
				out = after(call.Output, out)
			}
			out = clamp(out)
			call.Output = &out
		}
		// Published items are shared with subscribers, so replace the call instead of mutating it.
		t.items[n].Call = &call
		return t.items[n], true

	case "result":
		if e.ParentToolUseID == "" {
			t.closeDrafts()
		}
		if n := t.lastAt(); e.ParentToolUseID == "" && n >= 0 && t.items[n].Kind == "result" {
			last := &t.items[n]
			switch {
			// Claude times a turn an interrupt or error ended, and may mark a stop pocketd ended for it again.
			case !last.OK && (e.OK || e.Error == "interrupted" && last.Error == "interrupted"):
				return proto.Item{}, false
			// Claude times a turn it goes on with, as for a goal not yet met, before the user interrupts it.
			case last.OK && e.Error == "interrupted":
				last.OK, last.Error, last.Stopped = false, e.Error, t.takeStopper()
				return *last, true
			}
		}
		it := proto.Item{Kind: "result", OK: e.OK, DurationMs: e.DurationMs, Error: e.Error, Usage: e.Usage}
		if e.ParentToolUseID == "" && e.Error == "interrupted" {
			it.Stopped = t.takeStopper()
		}
		return t.append(it, e.ParentToolUseID, ts), true

	// Claude went on after an error it ended the turn with, so the error only interrupted it.
	case "retried":
		n := t.lastAt()
		// Claude's stream drafts the reply it retried with before its transcript writes it.
		for _, open := t.draft[n]; open; _, open = t.draft[n] {
			n = t.lastBefore(n)
		}
		if n < 0 || t.items[n].Kind != "result" || t.items[n].OK || t.items[n].Error == "interrupted" {
			return proto.Item{}, false
		}
		last := &t.items[n]
		*last = proto.Item{ID: last.ID, Seq: last.Seq, Ts: last.Ts, Kind: "notice", Error: last.Error}
		return *last, true

	case "notice":
		return t.append(proto.Item{Kind: "notice", Text: e.Text, Switch: e.Switch, Origin: e.Origin}, e.ParentToolUseID, ts), true

	case "delivery":
		return t.append(proto.Item{Kind: "delivery", Delivery: e.Delivery}, "", ts), true

	case "host_link":
		return t.append(proto.Item{Kind: "host_link", HostLink: e.HostLink}, "", ts), true

	case "connector_request":
		return t.append(proto.Item{Kind: "connector_request", ConnectorRequest: e.ConnectorRequest}, "", ts), true

	case "file":
		return t.append(proto.Item{Kind: "file", File: e.File}, "", ts), true

	case "ask":
		n := slices.IndexFunc(t.items, func(it proto.Item) bool { return it.Ask != nil && it.Ask.RequestID == e.Ask.RequestID })
		if n < 0 {
			return t.append(proto.Item{Kind: "ask", Ask: e.Ask}, "", ts), true
		}
		changed := !reflect.DeepEqual(t.items[n].Ask, e.Ask)
		t.items[n].Ask = e.Ask
		return t.items[n], changed

	case "handoff":
		n := slices.IndexFunc(t.items, func(it proto.Item) bool { return it.Handoff != nil && it.Handoff.TaskID == e.Handoff.TaskID })
		if n < 0 {
			// One that had ended before it ever showed is from before hand-offs had an item.
			if e.Handoff.State != proto.HandoffWorking {
				return proto.Item{}, false
			}
			return t.append(proto.Item{Kind: "handoff", Handoff: e.Handoff}, "", ts), true
		}
		// Changes are heard after they commit, so a late one may say it still works.
		if t.items[n].Handoff.State != proto.HandoffWorking || *t.items[n].Handoff == *e.Handoff {
			return proto.Item{}, false
		}
		t.items[n].Handoff = e.Handoff
		return t.items[n], true

	case "report":
		if slices.ContainsFunc(t.items, func(it proto.Item) bool { return it.Kind == "report" && it.Via != nil && it.Via.TaskID == e.Via.TaskID }) {
			return proto.Item{}, false
		}
		return t.append(proto.Item{Kind: "report", Text: e.Text, Via: e.Via}, "", ts), true

	case "compacted":
		return t.append(proto.Item{Kind: "compact", Trigger: e.Trigger}, e.ParentToolUseID, ts), true

	case "error":
		return t.append(proto.Item{Kind: "result", OK: false, Error: e.Error}, e.ParentToolUseID, ts), true
	}
	return proto.Item{}, false
}

// after is what a background agent said last. An agent that has reported often adds a short line about a stray
// notification as it ends, so a shorter last word follows what it said before instead of hiding it.
func after(before *string, last string) string {
	if before == nil || len(last) >= len(*before) {
		return last
	}
	return *before + "\n\n" + last
}

func textKind(kind string) string {
	if kind == "thinking" {
		return "thinking"
	}
	return "assistant"
}

// call is the index of the tool call toolUseID names, or -1. A call's sub-agent outlives the epoch it began in.
func (t *Timeline) call(toolUseID string) int {
	if n, ok := t.tools[toolUseID]; ok {
		return n
	}
	for n := len(t.items) - 1; n >= 0; n-- {
		if c := t.items[n].Call; c != nil && c.ToolUseID == toolUseID {
			return n
		}
	}
	return -1
}

// Lasting returns the tool use ids of the calls running on in the background, sub-agents and commands, oldest first.
func (t *Timeline) Lasting() []string {
	t.mu.Lock()
	defer t.mu.Unlock()
	var ids []string
	for id := range t.lasting {
		ids = append(ids, id)
	}
	slices.SortFunc(ids, func(a, b string) int { return t.tools[a] - t.tools[b] })
	return ids
}

// Running returns the tool use ids of the calls still running, oldest first.
func (t *Timeline) Running() []string {
	t.mu.Lock()
	defer t.mu.Unlock()
	var ids []string
	for id, n := range t.tools {
		if t.items[n].Call.Status == "running" {
			ids = append(ids, id)
		}
	}
	slices.SortFunc(ids, func(a, b string) int { return t.tools[a] - t.tools[b] })
	return ids
}

// WorkflowStopped is the output of a workflow's agent that was still running when its workflow ended.
const WorkflowStopped = "Stopped when its workflow ended"

// EndedWorkflow says whether call is a Workflow call that has ended.
func (t *Timeline) EndedWorkflow(call string) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	n := t.call(call)
	return n >= 0 && t.items[n].Call.Name == "Workflow" && t.items[n].Call.Status != "running"
}

// RunningUnder returns the tool use ids of the calls still running that call's sub-agent or workflow made.
func (t *Timeline) RunningUnder(call string) []string {
	t.mu.Lock()
	defer t.mu.Unlock()
	var ids []string
	for id, n := range t.tools {
		if it := t.items[n]; it.ParentToolUseID == call && it.Call.Status == "running" {
			ids = append(ids, id)
		}
	}
	slices.SortFunc(ids, func(a, b string) int { return t.tools[a] - t.tools[b] })
	return ids
}

// LastingAgents returns the task ids of the sub-agents and workflows running on in the background, oldest first.
func (t *Timeline) LastingAgents() []string {
	t.mu.Lock()
	defer t.mu.Unlock()
	var ids []string
	for id, n := range t.tasks {
		if c := t.items[n].Call; t.lasting[c.ToolUseID] && runsAgents(c) {
			ids = append(ids, id)
		}
	}
	slices.SortFunc(ids, func(a, b string) int { return t.tasks[a] - t.tasks[b] })
	return ids
}

// runsAgents says whether c is a sub-agent's or a workflow's call.
func runsAgents(c *proto.ToolCall) bool { return c.Detail.Kind == "task" || c.Name == "Workflow" }

// TaskOf is the task id of the call toolUseID, "" when it isn't a background task.
func (t *Timeline) TaskOf(toolUseID string) string {
	t.mu.Lock()
	defer t.mu.Unlock()
	for id, n := range t.tasks {
		if t.items[n].Call.ToolUseID == toolUseID {
			return id
		}
	}
	return ""
}

// InBackground says whether id, a tool call's or a task's, names a call still running in the background.
func (t *Timeline) InBackground(id string) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	n, ok := t.tasks[id]
	if !ok {
		n, ok = t.tools[id]
	}
	return ok && t.lasting[t.items[n].Call.ToolUseID] && t.items[n].Call.Status == "running"
}

// BackgroundAgents counts the sub-agents and workflows running on in the background past their turn whose end a turn waits for.
func (t *Timeline) BackgroundAgents() int {
	t.mu.Lock()
	defer t.mu.Unlock()
	n := 0
	for id := range t.lasting {
		if i, ok := t.tools[id]; ok && runsAgents(t.items[i].Call) && !t.detached[id] {
			n++
		}
	}
	return n
}

// Page returns up to limit of the agent's own items newer than sinceSeq, newest last.
func (t *Timeline) Page(sinceSeq int64, limit int) ([]proto.Item, bool) {
	return t.page(sinceSeq, limit, false)
}

// PageWithSubagents is Page with its sub-agents' items too.
func (t *Timeline) PageWithSubagents(sinceSeq int64, limit int) ([]proto.Item, bool) {
	return t.page(sinceSeq, limit, true)
}

func (t *Timeline) page(sinceSeq int64, limit int, subagents bool) ([]proto.Item, bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	var newer []proto.Item
	for _, it := range t.items {
		if it.Seq > sinceSeq && (subagents || it.ParentToolUseID == "") {
			newer = append(newer, it)
		}
	}
	items := newer[len(newer)-min(len(newer), max(0, limit)):]
	return append([]proto.Item(nil), items...), len(items) < len(newer) || sinceSeq > 0
}

// Before returns up to limit items older than beforeSeq, newest last, with
// sub-agents' items when subagents is set. older is exact: true only when an
// item older than the first returned exists.
func (t *Timeline) Before(beforeSeq int64, limit int, subagents bool) (items []proto.Item, older bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	var earlier []proto.Item
	for _, it := range t.items {
		if it.Seq < beforeSeq && (subagents || it.ParentToolUseID == "") {
			earlier = append(earlier, it)
		}
	}
	items = earlier[len(earlier)-min(len(earlier), max(0, limit)):]
	return append([]proto.Item(nil), items...), len(items) < len(earlier)
}

// ShowsPage says whether this conversation offers the page at path: html_render showed it, or the agent's reply links it.
func (t *Timeline) ShowsPage(path string) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return ShowsPage(t.items, path)
}

func ShowsPage(items []proto.Item, path string) bool {
	return RenderedPage(items, path) || LinksPage(items, path)
}

// RenderedPage checks the result of a successful Zoes html_render call, never a
// path proposed in the input or returned by another tool.
func RenderedPage(items []proto.Item, path string) bool {
	return slices.ContainsFunc(items, func(it proto.Item) bool {
		shown, _, ok := renderedPage(it)
		return ok && shown == path
	})
}

func (t *Timeline) RenderedCall(callID string) (path, title string, ok bool) {
	t.mu.Lock()
	defer t.mu.Unlock()
	return RenderedCall(t.items, callID)
}

func RenderedCall(items []proto.Item, callID string) (path, title string, ok bool) {
	for _, it := range items {
		if it.Call != nil && it.Call.ToolUseID == callID {
			if path, title, ok = renderedPage(it); ok {
				return path, title, true
			}
		}
	}
	return "", "", false
}

func renderedPage(it proto.Item) (path, title string, ok bool) {
	c := it.Call
	if it.Kind != "tool" || c == nil || c.Status != "ok" || c.Output == nil {
		return "", "", false
	}
	name := c.Name
	if name == "" && c.Detail.Kind == "other" {
		name = c.Detail.Name
	}
	switch name {
	case "mcp__zoes__html_render", "zoes.html_render", "mcp__anywhere__html_render", "anywhere.html_render":
		var result struct {
			Path  string `json:"path"`
			Title string `json:"title"`
		}
		if json.Unmarshal([]byte(*c.Output), &result) != nil || result.Path == "" {
			return "", "", false
		}
		return result.Path, result.Title, true
	}
	return "", "", false
}

// markdown reads a reply with the extensions the phone's parser has on. What counts as a link decides what a phone may
// read, so a parser answers that, not a pattern.
var markdown = goldmark.New(goldmark.WithExtensions(extension.GFM, extension.Footnote)).Parser()

// LinksPage says whether the agent's reply offers the file at path as a link or a path in a code span, the two things a
// phone opens on a tap. A page written by a shell command has no html_render call to name it. What the user wrote, what a
// tool printed, a code block and an image's source offer nothing.
func LinksPage(items []proto.Item, path string) bool {
	return slices.ContainsFunc(items, func(it proto.Item) bool {
		// Only a reply that may name a page is worth parsing.
		return it.Kind == "assistant" && strings.Contains(strings.ToLower(it.Text), ".htm") && links(it.Text, path)
	})
}

// links says whether the Markdown text has a link or a code span naming the file at path.
func links(text, path string) bool {
	source, found := []byte(text), false
	_ = ast.Walk(markdown.Parse(gmtext.NewReader(source)), func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		var link string
		switch n := n.(type) {
		case *ast.Link:
			link = string(util.ResolveEntityNames(util.ResolveNumericReferences(util.UnescapePunctuations(n.Destination))))
		case *ast.AutoLink:
			link = string(n.URL(source))
		case *ast.CodeSpan:
			for c := n.FirstChild(); c != nil; c = c.NextSibling() {
				if t, ok := c.(*ast.Text); ok {
					link += string(t.Segment.Value(source))
				}
			}
		default:
			return ast.WalkContinue, nil
		}
		if found = linkedFile(link) == path; found {
			return ast.WalkStop, nil
		}
		return ast.WalkContinue, nil
	})
	return found
}

var (
	// fileScheme and lineSuffix are what a link to a file may carry around its path.
	fileScheme = regexp.MustCompile(`(?i)^file://`)
	lineSuffix = regexp.MustCompile(`(:[0-9]+){1,2}$`)
)

// linkedFile is the path a link names, as the phone reads it (MarkdownLink.target): no file://, #heading or :line:col,
// then percent-decoded.
func linkedFile(link string) string {
	path, _, _ := strings.Cut(fileScheme.ReplaceAllString(link, ""), "#")
	path = lineSuffix.ReplaceAllString(path, "")
	if decoded, err := url.PathUnescape(path); err == nil {
		return decoded
	}
	return path
}

// imageDest is the destination of a Markdown image, ![alt](dest) or ![alt](<dest>).
var imageDest = regexp.MustCompile(`!\[[^\]]*\]\((?:<([^>]+)>|((?:[^()\s]|\([^()\s]*\))+))`)

// EmbedsImage says whether the agent's reply embeds the image at path, as ![alt](path) or ![alt](<path>).
func (t *Timeline) EmbedsImage(path string) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return EmbedsImage(t.items, path)
}

func EmbedsImage(items []proto.Item, path string) bool {
	return slices.ContainsFunc(items, func(it proto.Item) bool {
		return it.Kind == "assistant" && slices.ContainsFunc(imageDest.FindAllStringSubmatch(it.Text, -1), func(m []string) bool {
			dest := m[1] + m[2]
			if decoded, err := url.PathUnescape(dest); err == nil {
				dest = decoded
			}
			return dest == path
		})
	})
}

func clamp(out string) string {
	if len(out) <= proto.ToolOutputLimit {
		return out
	}
	cut := proto.ToolOutputLimit
	for cut > 0 && out[cut]&0xC0 == 0x80 {
		cut--
	}
	return out[:cut] + "\n… truncated"
}

func taskItems(raw json.RawMessage) ([]proto.TaskItem, bool) {
	var in struct {
		Todos []json.RawMessage `json:"todos"`
	}
	if json.Unmarshal(raw, &in) != nil || in.Todos == nil {
		return nil, false
	}
	items := make([]proto.TaskItem, len(in.Todos))
	for n, todo := range in.Todos {
		var entry toolInput
		_ = json.Unmarshal(todo, &entry)
		status := entry.get("status")
		if status != "in_progress" && status != "completed" {
			status = "pending"
		}
		items[n] = proto.TaskItem{Text: entry.get("content"), Status: status}
	}
	return items, true
}

// createdTaskID is the id in a TaskCreate's result, "Task #3 created successfully: …".
func createdTaskID(out *string) string {
	if out == nil {
		return ""
	}
	rest, ok := strings.CutPrefix(*out, "Task #")
	id, _, created := strings.Cut(rest, " created")
	if !ok || !created {
		return ""
	}
	return id
}

// claudeTask is the index of the task a TaskUpdate names, or -1.
func (t *Timeline) claudeTask(raw json.RawMessage) int {
	var in toolInput
	_ = json.Unmarshal(raw, &in)
	return slices.IndexFunc(t.claudeTasks, func(c proto.TaskItem) bool { return c.ID == in.get("taskId") })
}

// applyTaskCall applies a TaskCreate or TaskUpdate that succeeded, reporting whether the list changed.
func (t *Timeline) applyTaskCall(call Event, out *string) bool {
	var in toolInput
	_ = json.Unmarshal(call.Input, &in)
	if call.Name == "TaskCreate" {
		id := createdTaskID(out)
		if id == "" {
			return false
		}
		t.claudeTasks = append(t.claudeTasks, proto.TaskItem{ID: id, Text: in.get("subject"), Status: "pending"})
		return true
	}
	i := t.claudeTask(call.Input)
	if i < 0 {
		return false
	}
	was := t.claudeTasks[i]
	switch status := in.get("status"); status {
	case "deleted":
		t.claudeTasks = slices.Delete(t.claudeTasks, i, i+1)
		return true
	case "pending", "in_progress", "completed":
		t.claudeTasks[i].Status = status
	}
	if subject := in.get("subject"); subject != "" {
		t.claudeTasks[i].Text = subject
	}
	return t.claudeTasks[i] != was
}

func (t *Timeline) appendClaudeTasks(parent string, ts int64) proto.Item {
	return t.append(proto.Item{Kind: "tasks", Tasks: slices.Clone(t.claudeTasks)}, parent, ts)
}

func planText(raw json.RawMessage) (string, bool) {
	var in struct {
		Plan *string `json:"plan"`
	}
	if json.Unmarshal(raw, &in) != nil || in.Plan == nil {
		return "", false
	}
	return *in.Plan, true
}
