package orch

import (
	"cmp"
	"encoding/json"
	"fmt"
	"pocketd/internal/machine"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

// AgentInfo is what the rules need to know about an agent kind.
type AgentInfo struct {
	Known     bool
	Access    []string // the access levels it offers
	NeverAsks bool     // it always runs Full
	CanSteer  bool     // it takes a message mid-turn without cutting its tools
}

// State is everything decide reads, loaded by the engine before it runs.
type State struct {
	Now         int64
	Session     *Session
	Queue       []QueueEntry // the session's entries not sent or cancelled, by order
	Children    []Delegation // delegations the session started
	Turn        int64        // the session's latest turn, for a delegate or a stop
	HomeChat    bool         // the session is a bot's Home chat
	Task        *Delegation  // the delegation the payload names
	Subtree     []Delegation // Task and every delegation under it, deepest first
	Parent      *Session     // Task's parent, for a settle
	Request     *Request
	Other       *Session // the payload's target session
	Related     bool     // Other is the session's parent, child, fork or source
	Running     int      // sessions agents started on this Mac: launching, or running and not yet settled
	Limits      Limits
	Self        AgentInfo // the session's own agent
	Target      AgentInfo // the payload's agent
	Held        []string  // task ids the session holds
	Starting    bool      // a turn start the session was sent is still out
	ChildTurn   int64     // the latest turn of Task's child, for a settle that names its turn
	ChildQueued bool      // Task's child has a prompt queued for its next turn
	// HandedDepth is the depth of the hand-off whose turn the session is in; 0 when its turn is no hand-off's.
	HandedDepth int
	// Handed are the hand-offs delivered to or queued in the session, a Home chat (home.move).
	Handed []Delegation
	// Next is the Home chat that follows the session, NextQueue what it has queued and NextAsleep whether its bot is
	// paused (home.move).
	Next       *Session
	NextQueue  []QueueEntry
	NextAsleep bool
	// Asleep says the session is a Home chat of a paused bot: it takes no turn.
	Asleep bool
	// Hop is the bot store's verdict on a delegate command's hand-off; zero for a session that is no bot.
	Hop Hop
	// Goal is the goal the payload or Task names, and GoalTasks every task of it.
	Goal      *Goal
	GoalTasks []Delegation
	// Worker is Task's child session, for a goal retry.
	Worker *Session
}

// Decision is what a command does: facts, row writes, effects and the
// commands it sets off in other sessions.
type Decision struct {
	Events      []Event
	Effects     []Effect
	Delegations []Delegation
	Queue       []QueueEntry
	Requests    []Request
	Goals       []Goal
	Lineage     []Session // parent_id, relationship, depth, created_by
	Transfers   []Transfer
	Hold        []string
	Unhold      []string
	Archive     []string
	Follow      []Command
	Result      any
}

type (
	SendPayload struct {
		Handoff *proto.ChatHandoff `json:"handoff,omitempty"`
		Text    string             `json:"text"`
		Mode    string             `json:"mode,omitempty"` // auto, queue, steer, restart
		Origin  string             `json:"origin,omitempty"`
		Refs    []string           `json:"refs,omitempty"`
	}
	EntryPayload struct {
		EntryID string `json:"entryId"`
		Text    string `json:"text,omitempty"`
		Before  string `json:"before,omitempty"` // reorder: the entry it moves ahead of; "" moves it last
		Ref     string `json:"ref,omitempty"`
	}
	// StopPayload says who stopped the turn: proto.StoppedByOwner or a bot's id, "" for nobody to name.
	StopPayload struct {
		By string `json:"by,omitempty"`
	}
	RequestPayload struct {
		RequestID string            `json:"requestId"`
		Kind      string            `json:"kind,omitempty"`
		Payload   json.RawMessage   `json:"payload,omitempty"`
		Decision  string            `json:"decision,omitempty"`
		Option    string            `json:"option,omitempty"`
		Message   string            `json:"message,omitempty"`
		Answers   map[string]string `json:"answers,omitempty"`
		// User is the user's own answer from a client: it answers a permission
		// ask too, and only the broker says whether the ask is still open.
		User bool `json:"user,omitempty"`
	}
	DelegatePayload struct {
		OwnerThread     bool   `json:"ownerThread,omitempty"`
		TaskID          string `json:"taskId,omitempty"`
		Agent           string `json:"agent"`
		Model           string `json:"model,omitempty"`
		Effort          string `json:"effort,omitempty"`
		Title           string `json:"title"`
		Brief           string `json:"brief"`
		Role            string `json:"role,omitempty"`
		Isolation       string `json:"isolation,omitempty"`
		Mode            string `json:"mode,omitempty"`
		CompletionWake  string `json:"completionWake,omitempty"`
		ClientRequestID string `json:"clientRequestId,omitempty"`
		Environment     string `json:"environmentId,omitempty"`
		HostProject     string `json:"hostProject,omitempty"`
		// RequiresOS is "macos" or "linux", or "" for any OS.
		RequiresOS string `json:"requiresOs,omitempty"`
		// OutsideGit is the caller's Project not being a git repository, which the tool finds.
		OutsideGit bool `json:"outsideGit,omitempty"`
		// Bot is the member the caller hands the job to, by name or by a template key; empty or "dev" starts a worker.
		Bot string `json:"bot,omitempty"`
		// Project is the project the call names, for a caller in none; a path here, ignored with an Environment.
		Project string `json:"project,omitempty"`
		// Goal is the goal the task works toward; a hand-off with one makes the bot it goes to answer for it.
		Goal string `json:"goal,omitempty"`
	}
	TaskPayload struct {
		Access         string         `json:"access,omitempty"`
		Environment    string         `json:"environmentId,omitempty"`
		MachineName    string         `json:"machineName,omitempty"`
		ResultBranch   string         `json:"resultBranch,omitempty"`
		Diff           proto.WorkDiff `json:"diff,omitzero"`
		TaskID         string         `json:"taskId"`
		ChildID        string         `json:"childId,omitempty"`
		Status         string         `json:"status,omitempty"`
		Summary        string         `json:"summary,omitempty"`
		Error          string         `json:"error,omitempty"`
		CompletionWake string         `json:"completionWake,omitempty"`
		WorkState      string         `json:"workState,omitempty"`
		Stopped        bool           `json:"stopped,omitempty"`
		// Turn is the child's turn whose end settles the task.
		Turn int64 `json:"turn,omitempty"`
		// Brief is the prompt a follow-up opens with.
		Brief string      `json:"brief,omitempty"`
		PR    proto.PRRef `json:"pr,omitzero"`
	}
	// StartPayload is the user's agent.create from a client, and who asked: Key is the requester.
	StartPayload struct {
		Owner bool             `json:"owner,omitempty"`
		Key   string           `json:"key"`
		Spec  proto.LaunchSpec `json:"spec"`
	}
	// LaunchPayload is an agent.launch effect: what the launcher needs.
	LaunchPayload struct {
		Caller      string `json:"caller,omitempty"`
		TaskID      string `json:"taskId,omitempty"`
		TransferID  string `json:"transferId,omitempty"`
		Parent      string `json:"parent,omitempty"`
		Agent       string `json:"agent"`
		Model       string `json:"model,omitempty"`
		Effort      string `json:"effort,omitempty"`
		Access      string `json:"access,omitempty"`
		Prompt      string `json:"prompt,omitempty"`
		Title       string `json:"title,omitempty"`
		Project     string `json:"project,omitempty"`
		Cwd         string `json:"cwd,omitempty"`
		Checkout    string `json:"checkout,omitempty"` // root, worktree, existing_worktree, shared
		Worktree    string `json:"worktree,omitempty"`
		Branch      string `json:"branch,omitempty"`
		Fork        string `json:"fork,omitempty"` // native fork of this session
		Context     string `json:"context,omitempty"`
		Depth       int    `json:"depth,omitempty"`
		CreatedBy   string `json:"createdBy,omitempty"`
		Rel         string `json:"relationship,omitempty"`
		Chat        bool   `json:"chat,omitempty"`
		Env         string `json:"environmentId,omitempty"`
		HostProject string `json:"hostProject,omitempty"`
		RequiresOS  string `json:"requiresOs,omitempty"`
		SteppedDown string `json:"steppedDown,omitempty"`
		// Bot is the member name the caller gave; a launch queued by 0.1.81 carries a role here.
		Bot string `json:"bot,omitempty"`
		// BotID is the member the child runs as, by bots.id; "" under a bot parent starts a worker of its run.
		BotID string `json:"botId,omitempty"`
		// FromBot marks a launch a bot asked for: its worktree starts from the project's default branch, as the bot
		// shares no checkout with its owner. A launch of the owner's own starts from the checkout they are in.
		FromBot bool `json:"fromBot,omitempty"`
	}
	TurnPayload struct {
		Handoff *proto.ChatHandoff `json:"handoff,omitempty"`
		Text    string             `json:"text"`
		Key     string             `json:"key"`
		Origin  string             `json:"origin,omitempty"`
		// Refs are the tasks the turn is for: a hand-off's turn names its task, which settles by that turn.
		Refs []string `json:"refs,omitempty"`
	}
	// HandoffPayload is EffHandoff's: the task, its caller (parent) and the bot whose Home chat takes it. Brief is the
	// whole text of the hand-off's turn, which delegation.started sends to the Home chat.
	HandoffPayload struct {
		TaskID string `json:"taskId"`
		Parent string `json:"parent"`
		BotID  string `json:"botId"`
		Group  string `json:"group,omitempty"`
		Title  string `json:"title"`
		Brief  string `json:"brief"`
		Depth  int    `json:"depth"`
	}
	DeliveryPayload struct {
		TaskIDs  []string           `json:"taskIds"`
		ChildIDs []string           `json:"childIds"`
		Outcome  string             `json:"outcome"`
		Question string             `json:"question,omitempty"`
		Titles   []string           `json:"titles,omitempty"`
		Agents   []string           `json:"agents,omitempty"`
		PRs      []proto.DeliveryPR `json:"prs,omitempty"`
	}
	ConfigPayload struct {
		Agent   string            `json:"agent,omitempty"`
		Model   string            `json:"model,omitempty"`
		Effort  string            `json:"effort,omitempty"`
		Options map[string]string `json:"options,omitempty"`
	}
	// SettingsPayload is the user's own switch from a client; unlike session.configure, it sets the access too.
	SettingsPayload struct {
		Model   string            `json:"model,omitempty"`
		Effort  string            `json:"effort,omitempty"`
		Options map[string]string `json:"options,omitempty"`
		Access  string            `json:"access,omitempty"`
	}
	TitlePayload struct {
		Title string `json:"title,omitempty"`
	}
	OrganizePayload struct {
		Action string `json:"action"`
	}
	HoldPayload struct {
		TaskIDs []string `json:"taskIds"`
		Waiting bool     `json:"waiting"`
	}
	StopTaskPayload struct {
		TaskID string `json:"taskId"`
	}
	TransferPayload struct {
		TransferID  string `json:"transferId,omitempty"`
		TargetID    string `json:"targetId,omitempty"`
		Agent       string `json:"agent,omitempty"`
		Model       string `json:"model,omitempty"`
		Isolation   string `json:"isolation,omitempty"`
		Title       string `json:"title,omitempty"`
		Prompt      string `json:"prompt,omitempty"`
		SourcePoint int64  `json:"sourcePoint,omitempty"`
		Context     string `json:"context,omitempty"`
		Native      bool   `json:"native,omitempty"`
	}
)

// decide is pure: it reads st and cmd and returns what the command does.
func decide(st State, cmd Command) (Decision, error) {
	if cmd.AccessCeiling != "" && st.Session != nil && Broader(st.Session.Access, cmd.AccessCeiling) {
		parent := *st.Session
		parent.Access = cmd.AccessCeiling
		st.Session = &parent
	}
	ids := idSeq{base: cmd.ID}
	switch cmd.Kind {
	case CmdMessageSend:
		var p SendPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return send(st, cmd, p, &ids)
	case CmdQueueDrain:
		return drain(st, cmd)
	case CmdHomeMove:
		var p TaskPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return moveHome(st, p.ChildID)
	case CmdQueueSent, CmdQueueUnsent:
		var p TurnPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return delivered(st, cmd, p.Key)
	case CmdQueueEdit, CmdQueueCancel, CmdQueueReorder, CmdQueueSendNow, CmdQueueCancelRefs:
		var p EntryPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return queueEdit(st, cmd, p)
	case CmdTurnInterrupt:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffInterrupt, stopper(cmd))}, Events: stopEvents(st)}, nil
	case CmdTurnSendNow:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffSendNow, nil)}}, nil
	case CmdSessionStop:
		return stop(st, cmd)
	case CmdSessionClose:
		if st.Session == nil {
			return Decision{}, refuse(CodeNotFound, "Unknown session "+cmd.Session)
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffClose, nil)}}, nil
	case CmdRequestOpen, CmdRequestClose, CmdRequestAnswer:
		var p RequestPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return request(st, cmd, p)
	case CmdDelegate:
		var p DelegatePayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return delegate(st, cmd, p, &ids)
	case CmdDelegateStart, CmdDelegateStarted, CmdDelegateFailed, CmdDelegateSettle, CmdDelegateFollow, CmdDelegateCancel, CmdDelegateWake, CmdDelegateWaited:
		var p TaskPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return task(st, cmd, p, &ids)
	case CmdQueueRelease:
		return release(st, cmd), nil
	case CmdDelegatePump:
		return pump(st, cmd)
	case CmdWakeDeliver:
		return deliver(st, cmd, &ids)
	case CmdParentIdle:
		return parentIdle(st, cmd)
	case CmdSessionCreate:
		var p LaunchPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		if st.Session != nil {
			if st.Session.Bot != "" {
				return Decision{}, refuse(CodeInvalid, botNoThreads)
			}
			access, stepped, err := Access(st.Session.Access, st.Target)
			if err != nil {
				return Decision{}, err
			}
			p.Access, p.SteppedDown = access, stepped
		}
		if err := macFull(st); err != nil {
			return Decision{}, err
		}
		e := effect("launch:"+cmd.ID, EffLaunch, p)
		e.Then = CmdSessionLaunched
		return Decision{Effects: []Effect{e}, Result: map[string]string{"status": "starting", "access": p.Access, "steppedDown": p.SteppedDown}}, nil
	case CmdSessionStart:
		return Decision{Effects: []Effect{{Lane: cmd.ID, Kind: EffCreate, Payload: cmd.Payload}}}, nil
	case CmdSessionLaunched:
		var p struct {
			AgentID string `json:"childId"`
			LaunchPayload
		}
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		if p.AgentID == "" {
			return Decision{}, nil
		}
		createdBy := p.CreatedBy
		if createdBy == "" {
			createdBy = "agent"
		}
		return Decision{Lineage: []Session{{ID: p.AgentID, CreatedBy: createdBy, ParentID: p.Parent, Relationship: p.Rel, Depth: p.Depth}}}, nil
	case CmdSessionRename:
		var p TitlePayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		if err := live(st); err != nil {
			return Decision{}, err
		}
		if strings.TrimSpace(p.Title) == "" {
			return Decision{}, refuse(CodeInvalid, "A title can't be empty")
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffRename, p)}}, nil
	case CmdSessionRetitle:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		return Decision{Effects: []Effect{effect("naming:"+cmd.Session, EffNaming, nil)}}, nil
	case CmdSessionConfig:
		var p ConfigPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		if err := live(st); err != nil {
			return Decision{}, err
		}
		if p.Agent != "" && p.Agent != st.Session.Agent {
			return Decision{}, refuse(CodeUnsupported, "A session stays one agent. Fork it with zoes_thread_transfer to continue on "+p.Agent)
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffConfigure, p)}}, nil
	case CmdSessionSettings:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		return Decision{Effects: []Effect{{Lane: cmd.Session, Kind: EffSettings, Payload: cmd.Payload}}}, nil
	case CmdSessionOrganize:
		var p OrganizePayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return organize(st, cmd, p)
	case CmdBackgroundHold:
		var p HoldPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return hold(st, cmd, p)
	case CmdWorkflowStop:
		var p StopTaskPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		if err := live(st); err != nil {
			return Decision{}, err
		}
		if st.Session.Agent != "claude" {
			return Decision{}, refuse(CodeUnsupported, "Only Claude runs workflows a tool can stop")
		}
		return Decision{Effects: []Effect{effect(cmd.Session, EffStopTask, p)}}, nil
	case CmdGoalOpen, CmdGoalCheck, CmdGoalRetry, CmdGoalUpdate:
		var p GoalPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return goalCommand(st, cmd, p, &ids)
	case CmdTransferFork, CmdTransferMerge, CmdTransferStarted:
		var p TransferPayload
		if err := decode(cmd, &p); err != nil {
			return Decision{}, err
		}
		return transfer(st, cmd, p, &ids)
	}
	return Decision{}, refuse(CodeInvalid, "Unknown command "+cmd.Kind)
}

func decode(cmd Command, v any) error {
	if len(cmd.Payload) == 0 {
		return nil
	}
	if err := json.Unmarshal(cmd.Payload, v); err != nil {
		return refuse(CodeInvalid, "Bad "+cmd.Kind+": "+err.Error())
	}
	return nil
}

// idSeq names the rows a command creates from its id, so a replay names them the same.
type idSeq struct {
	base string
	n    int
}

func (s *idSeq) next(prefix string) string {
	s.n++
	return prefix + "_" + s.base + "_" + strconv.Itoa(s.n)
}

func live(st State) error {
	if st.Session == nil {
		return refuse(CodeNotFound, "Unknown session")
	}
	if st.Session.ClosedAt > 0 || st.Session.Status == "closed" {
		return refuse(CodeConflict, "This session is closed")
	}
	return nil
}

const refSteer = "steer"

func send(st State, cmd Command, p SendPayload, ids *idSeq) (Decision, error) {
	if err := live(st); err != nil {
		return Decision{}, err
	}
	if note, _ := NoteOf(p.Refs); strings.TrimSpace(p.Text) == "" && len(note.Files) == 0 {
		return Decision{}, refuse(CodeInvalid, "A message can't be empty")
	}
	origin := p.Origin
	if origin == "" {
		origin = OriginUser
	}
	var d Decision
	if st.Asleep {
		e := QueueEntry{ID: ids.next("q"), Session: st.Session.ID, Text: p.Text, Origin: origin, Ord: nextOrd(st.Queue), State: EntryHeld, Refs: append(slices.Clone(p.Refs), RefPaused), CreatedAt: st.Now}
		d.Queue = []QueueEntry{e}
		d.Events = []Event{{st.Session.ID, "queue.added", e}}
		d.Result = map[string]any{"queued": true, "entryId": e.ID}
		return d, nil
	}
	if origin == OriginUser {
		// A send releases what a Stop held.
		for _, e := range st.Queue {
			if e.State == EntryHeld {
				e.State = EntryPending
				d.Queue = append(d.Queue, e)
			}
		}
	}
	mode := p.Mode
	if mode == "" {
		mode = "auto"
	}
	if !slices.Contains([]string{"auto", "queue", "steer", "restart"}, mode) {
		return Decision{}, refuse(CodeInvalid, "mode is auto, queue, steer or restart")
	}
	busy := st.Session.Busy() || st.Starting || pendingAhead(st.Queue)
	if p.Handoff != nil && (busy || len(st.Queue) > 0 || origin != OriginUser || mode != "steer") {
		return Decision{}, refuse(CodeConflict, "Finish the current turn and queue before switching providers")
	}
	queueIt := mode == "queue" || mode == "auto" && busy && !(origin == OriginWake && st.Self.CanSteer)
	if origin == OriginQuestion {
		queueIt = busy
	}
	if queueIt {
		e := QueueEntry{ID: ids.next("q"), Session: st.Session.ID, Text: p.Text, Origin: origin, Ord: nextOrd(st.Queue), State: EntryPending, Refs: p.Refs, CreatedAt: st.Now}
		steer := mode == "auto" && origin == OriginUser && st.HomeChat && st.Self.CanSteer
		if steer {
			e.Refs = append(slices.Clone(e.Refs), refSteer)
		}
		d.Queue = append(d.Queue, e)
		d.Events = append(d.Events, Event{st.Session.ID, "queue.added", e})
		if steer || !st.Session.Busy() {
			d.Follow = append(d.Follow, Command{Kind: CmdQueueDrain, Session: st.Session.ID})
		}
		d.Result = map[string]any{"queued": true, "entryId": e.ID}
		return d, nil
	}
	if mode == "restart" && st.Session.Busy() {
		d.Effects = append(d.Effects, effect(st.Session.ID, EffInterrupt, nil))
		d.Events = append(d.Events, Event{st.Session.ID, "turn.restarted", nil})
	}
	eff := effect(st.Session.ID, EffTurnStart, TurnPayload{Text: p.Text, Key: cmd.ID, Origin: origin, Refs: p.Refs, Handoff: p.Handoff})
	// What queued behind this start goes out if no turn came of it, as no turn's end will send it.
	eff.Then, eff.Else = CmdQueueDrain, CmdQueueDrain
	d.Effects = append(d.Effects, eff)
	d.Events = append(d.Events, Event{st.Session.ID, "message.sent", map[string]string{"origin": origin}})
	d.Result = map[string]any{"queued": false}
	return d, nil
}

func pendingAhead(q []QueueEntry) bool {
	return slices.ContainsFunc(q, func(e QueueEntry) bool { return e.State == EntryPending || e.State == EntrySending })
}

func nextOrd(q []QueueEntry) float64 {
	top := 0.0
	for _, e := range q {
		top = max(top, e.Ord)
	}
	return top + 1
}

// A steer waits for the previous send to finish, but not for the turn to end.
func drain(st State, cmd Command) (Decision, error) {
	if st.Session == nil || st.Starting || st.Asleep || st.Session.ClosedAt > 0 {
		return Decision{}, nil
	}
	if slices.ContainsFunc(st.Queue, func(e QueueEntry) bool { return e.State == EntrySending }) {
		return Decision{}, nil
	}
	for _, e := range st.Queue {
		if e.State != EntryPending {
			continue
		}
		if st.Session.Busy() && !(st.Session.Status == "working" && st.Self.CanSteer && slices.Contains(e.Refs, refSteer)) {
			return Decision{}, nil
		}
		return sendEntry(st, e), nil
	}
	return Decision{}, nil
}

// sendEntry starts a turn with e; e counts as sent only once the agent takes it.
func sendEntry(st State, e QueueEntry) Decision {
	e.State = EntrySending
	eff := effect(st.Session.ID, EffTurnStart, TurnPayload{Text: e.Text, Key: e.ID, Origin: e.Origin, Refs: e.Refs})
	eff.Then, eff.Else = CmdQueueSent, CmdQueueUnsent
	return Decision{Queue: []QueueEntry{e}, Effects: []Effect{eff}}
}

// delivered settles a sending entry: sent, or pending again for the next idle.
func delivered(st State, cmd Command, id string) (Decision, error) {
	i := slices.IndexFunc(st.Queue, func(e QueueEntry) bool { return e.ID == id && e.State == EntrySending })
	if i < 0 {
		return Decision{}, nil
	}
	e := st.Queue[i]
	var d Decision
	if cmd.Kind == CmdQueueUnsent {
		e.State = EntryPending
		// A refused steer gets one ordinary delivery at idle.
		if slices.Contains(e.Refs, refSteer) {
			e.Refs = slices.DeleteFunc(slices.Clone(e.Refs), func(r string) bool { return r == refSteer })
			d.Follow = []Command{{Kind: CmdQueueDrain, Session: e.Session}}
		}
	} else {
		e.State = EntrySent
		d.Events = []Event{{e.Session, "queue.sent", e.ID}}
		if slices.ContainsFunc(st.Queue, func(q QueueEntry) bool { return q.State == EntryPending && slices.Contains(q.Refs, refSteer) }) {
			d.Follow = []Command{{Kind: CmdQueueDrain, Session: e.Session}}
		}
	}
	d.Queue = []QueueEntry{e}
	return d, nil
}

func queueEdit(st State, cmd Command, p EntryPayload) (Decision, error) {
	if cmd.Kind == CmdQueueCancelRefs {
		var d Decision
		for _, e := range st.Queue {
			if (e.State == EntryPending || pausedEntry(e)) && slices.Contains(e.Refs, p.Ref) {
				e.State = EntryCancelled
				d.Queue = append(d.Queue, e)
			}
		}
		return d, nil
	}
	i := slices.IndexFunc(st.Queue, func(e QueueEntry) bool { return e.ID == p.EntryID })
	if i < 0 {
		return Decision{}, refuse(CodeNotFound, "That queued message was sent or removed")
	}
	e := st.Queue[i]
	if e.State != EntryPending && e.State != EntryHeld {
		return Decision{}, refuse(CodeConflict, "That queued message is already on its way")
	}
	switch cmd.Kind {
	case CmdQueueEdit:
		if strings.TrimSpace(p.Text) == "" {
			return Decision{}, refuse(CodeInvalid, "A message can't be empty")
		}
		e.Text = p.Text
	case CmdQueueCancel:
		e.State = EntryCancelled
	case CmdQueueReorder:
		e.Ord = reorder(st.Queue, e.ID, p.Before)
	case CmdQueueSendNow:
		if st.Asleep {
			return Decision{}, refuse(CodeConflict, "This bot is paused; wake it to send")
		}
		return sendEntry(st, e), nil
	}
	return Decision{Queue: []QueueEntry{e}}, nil
}

// release makes what the pause held sendable again, in its order.
func release(st State, cmd Command) Decision {
	var d Decision
	for _, e := range st.Queue {
		if pausedEntry(e) {
			e.State, e.Refs = EntryPending, unpaused(e.Refs)
			d.Queue = append(d.Queue, e)
		}
	}
	d.Follow = []Command{{Kind: CmdQueueDrain, Session: cmd.Session}}
	return d
}

func pausedEntry(e QueueEntry) bool {
	return e.State == EntryHeld && slices.Contains(e.Refs, RefPaused)
}

func unpaused(refs []string) []string {
	return slices.DeleteFunc(slices.Clone(refs), func(r string) bool { return r == RefPaused })
}

// reorder is the order that puts id just ahead of before, or last.
func reorder(q []QueueEntry, id, before string) float64 {
	var rest []QueueEntry
	for _, e := range q {
		if e.ID != id && (e.State == EntryPending || e.State == EntryHeld) {
			rest = append(rest, e)
		}
	}
	if before == "" {
		return nextOrd(q)
	}
	for i, e := range rest {
		if e.ID == before {
			if i == 0 {
				return e.Ord - 1
			}
			return (rest[i-1].Ord + e.Ord) / 2
		}
	}
	return nextOrd(q)
}

// stopEvents notes that the session's running turn was asked to stop, so the
// turn that ends after it reads as interrupted whatever the agent reports.
func stopEvents(st State) []Event {
	if !st.Session.Busy() {
		return nil
	}
	return []Event{{st.Session.ID, "turn.interrupted", nil}}
}

func stopper(cmd Command) StopPayload {
	var p StopPayload
	json.Unmarshal(cmd.Payload, &p)
	return p
}

// stop is the user's Stop: the turn stops, wake and question notices go for
// good, the user's own queued messages wait for their next send, and wakes
// still due from the session's delegations are disposed.
func stop(st State, cmd Command) (Decision, error) {
	if err := live(st); err != nil {
		return Decision{}, err
	}
	d := Decision{Effects: []Effect{effect(cmd.Session, EffInterrupt, stopper(cmd))}, Events: stopEvents(st)}
	for _, e := range st.Queue {
		switch {
		case e.State != EntryPending:
		case e.Origin == OriginUser:
			e.State = EntryHeld
			d.Queue = append(d.Queue, e)
		default:
			e.State = EntryCancelled
			d.Queue = append(d.Queue, e)
			// A hand-off withdrawn before its turn settles, so the bot that handed it hears and gets its goal back.
			if e.Origin == OriginHandoff {
				for _, task := range e.Refs {
					d.Follow = append(d.Follow, NewCommand("", CmdDelegateCancel, cmd.Session, TaskPayload{TaskID: task}))
				}
			}
		}
	}
	for _, t := range st.Children {
		if t.Delivery == DeliverPending || t.Delivery == DeliverQueued || t.Delivery == DeliverWaiting {
			t.Delivery = DeliverDisposed
			d.Delegations = append(d.Delegations, t)
		}
	}
	// Stopping a bot also stops the workers this turn started; a hand-off is the other bot's work by now.
	for _, t := range st.Children {
		if !st.HomeChat || !st.Session.Busy() || t.ParentTurn != st.Turn || t.Terminal() || t.Home() {
			continue
		}
		// A queued one is cancelled here: a follow-up runs only after the pump of the cancel before it, which would
		// launch it.
		if t.Status == TaskQueued {
			t.Status, t.SettledAt, t.Delivery = TaskCancelled, st.Now, DeliverDisposed
			d.Delegations = append(d.Delegations, t)
			d.Events = append(d.Events, Event{cmd.Session, "delegation.cancelled", t.TaskID})
			continue
		}
		d.Follow = append(d.Follow, NewCommand("", CmdDelegateCancel, cmd.Session, TaskPayload{TaskID: t.TaskID}))
	}
	d.Events = append(d.Events, Event{cmd.Session, "session.stopped", nil})
	return d, nil
}

func request(st State, cmd Command, p RequestPayload) (Decision, error) {
	switch cmd.Kind {
	case CmdRequestOpen:
		r := Request{ID: p.RequestID, Session: cmd.Session, Kind: p.Kind, Payload: p.Payload, State: "open", CreatedAt: st.Now}
		d := Decision{Requests: []Request{r}, Events: []Event{{cmd.Session, "request.opened", map[string]string{"id": r.ID, "kind": r.Kind}}}}
		if st.Task == nil || st.Task.Terminal() {
			return d, nil
		}
		if p.Kind != "question" {
			// The task is unchanged, but its clients show the ask on it.
			d.Delegations = []Delegation{*st.Task}
			return d, nil
		}
		a := blocked(*st.Task, p.RequestID, p.Payload)
		d.Delegations, d.Follow, d.Effects = a.Delegations, a.Follow, a.Effects
		return d, nil
	case CmdRequestClose:
		d := Decision{Events: []Event{{cmd.Session, "request.closed", p.RequestID}}}
		if st.Request != nil {
			r := *st.Request
			r.State = "closed"
			r.ClosedAt, r.Outcome = st.Now, p.Decision
			if r.Kind == "question" && p.Decision == proto.AnswerOnce {
				_, r.Choice = questionChoices(r.Payload, p.Answers)
			}
			d.Requests = append(d.Requests, r)
		}
		switch {
		case st.Task == nil:
		case st.Task.PendingQuestion == p.RequestID:
			t := *st.Task
			t.PendingQuestion = ""
			d.Delegations = append(d.Delegations, t)
			d.Follow = append(d.Follow, NewCommand("", CmdQueueCancelRefs, t.ParentID, EntryPayload{Ref: p.RequestID}))
		case st.Request != nil && st.Request.Kind != "question":
			d.Delegations = append(d.Delegations, *st.Task)
		}
		return d, nil
	}
	if p.User {
		return Decision{Effects: []Effect{effect(cmd.Session, EffAnswer, p)}}, nil
	}
	if st.Request == nil || st.Request.State != "open" || st.Request.Session != cmd.Session {
		return Decision{}, refuse(CodeNotFound, "That question is no longer open")
	}
	if st.Request.Kind != "question" {
		return Decision{}, refuse(CodeForbidden, "Permission asks are answered by the user")
	}
	return Decision{Effects: []Effect{effect(st.Request.Session, EffAnswer, p)}}, nil
}

// blocked is a child's question reaching its task's parent.
func blocked(t Delegation, requestID string, payload json.RawMessage) Decision {
	t.PendingQuestion = requestID
	d := Decision{Delegations: []Delegation{t}}
	if t.Mode == "wait" && t.Delivery == DeliverWaiting {
		// The parent's wait reports hasPendingQuestion instead.
		return d
	}
	text := fmt.Sprintf("Delegated task %s (%q) is blocked on a question. Read it with zoes_pending_request (taskId %q) and answer it when the answer follows from the task or the user's instructions; otherwise ask the user.", t.TaskID, t.Title, t.TaskID)
	d.Follow = append(d.Follow, NewCommand("", CmdMessageSend, t.ParentID, SendPayload{Text: text, Origin: OriginQuestion, Refs: []string{requestID}}))
	d.Effects = append(d.Effects, effect(t.ParentID, EffDelivery, DeliveryPayload{TaskIDs: []string{t.TaskID}, ChildIDs: []string{t.ChildID}, Outcome: "asks", Question: QuestionText(payload), Titles: []string{t.Title}, Agents: []string{t.Agent}}))
	return d
}

// QuestionText is the first question an AskUserQuestion-shaped payload asks.
func QuestionText(raw json.RawMessage) string {
	var q struct {
		Questions []struct {
			Question string `json:"question"`
		} `json:"questions"`
		Question string `json:"question"`
	}
	json.Unmarshal(raw, &q)
	if len(q.Questions) > 0 {
		return q.Questions[0].Question
	}
	return q.Question
}

// Access is what a child of a parent at access runs at on target: the
// parent's, or the broadest narrower level the target offers.
func Access(parent string, target AgentInfo) (access, steppedDown string, err error) {
	if target.NeverAsks {
		if parent != "full" {
			return "", "", refuse(CodeForbidden, "That agent always runs with Full access; only a Full session can delegate to it")
		}
		return "full", "", nil
	}
	if len(target.Access) == 0 || slices.Contains(target.Access, parent) || parent == "settings" && slices.Contains(target.Access, "ask") {
		return parent, "", nil
	}
	best, rank := "", -1
	for _, a := range target.Access {
		if r := accessRank[a]; r <= accessRank[parent] && r > rank {
			best, rank = a, r
		}
	}
	if best == "" {
		return "", "", refuse(CodeForbidden, "That agent offers no access as narrow as this session's")
	}
	return best, best, nil
}

func delegate(st State, cmd Command, p DelegatePayload, ids *idSeq) (Decision, error) {
	if err := live(st); err != nil {
		return Decision{}, err
	}
	parent := *st.Session
	if p.OwnerThread && (st.Hop.Caller == nil || st.Hop.Target != "" || p.Bot != "") {
		return Decision{}, refuse(CodeForbidden, "Only a bot chat can own a thread")
	}
	if !p.OwnerThread && !parent.Busy() {
		return Decision{}, refuse(CodeInvalid, "Delegate from inside a turn of the calling session")
	}
	if strings.TrimSpace(p.Brief) == "" {
		return Decision{}, refuse(CodeInvalid, "A delegated task needs a brief")
	}
	if !st.Target.Known {
		return Decision{}, refuse(CodeInvalid, "Unknown agent "+p.Agent)
	}
	if err := hire(st, p); err != nil {
		return Decision{}, err
	}
	// A bot runs on the computer its owner picked, and its workers with it: a hand-off opens the bot where it runs, and
	// a bot's worker starts beside its Home chat, as that bot. An environment named for either changes nothing.
	if st.Hop.Target != "" || st.Hop.Caller != nil {
		p.Environment, p.HostProject, p.RequiresOS = "", "", ""
	}
	if p.RequiresOS != "" && p.RequiresOS != "macos" && p.RequiresOS != "linux" {
		return Decision{}, refuse(CodeInvalid, "requires.os is macos or linux")
	}
	if p.RequiresOS != "" && p.Environment != "auto" {
		return Decision{}, refuse(CodeInvalid, "requires needs environmentId auto; a Machine you name already fixes the OS")
	}
	// A hand-off to a bot runs in its Home chat at the bot's own mode, and goes any depth; session lineage caps plain
	// sessions' children.
	handoff := st.Hop.Target != ""
	if !handoff && st.Hop.Caller == nil && parent.Depth+1 > st.Limits.Depth {
		return Decision{}, refuse(CodeDepthExceeded, fmt.Sprintf("Delegation goes at most %d levels below a session you opened", st.Limits.Depth))
	}
	access, stepped := "", ""
	if !handoff {
		var err error
		if access, stepped, err = Access(parent.Access, st.Target); err != nil {
			return Decision{}, err
		}
	}
	project, named := parent.Project, ""
	if p.Environment == "" && p.Project != "" {
		project, named = p.Project, p.Project
	}
	// A bot's Home chat runs in its own folder, with no checkout, so the session it delegates from never says where
	// the code work goes: a worker goes to the bot's own project, or to the one the bot names.
	if st.Hop.Caller != nil && !handoff && p.Environment == "" && named == "" {
		project, named = st.Hop.Project, st.Hop.Project
	}
	if st.Hop.Caller != nil && !handoff && project == "" {
		return Decision{}, refuse(CodeInvalid, "You are in no project: name the repo the work runs in with project")
	}
	if st.Hop.Caller != nil && !handoff && len(st.Hop.Projects) > 0 && !slices.Contains(st.Hop.Projects, project) {
		return Decision{}, refuse(CodeInvalid, project+" is none of your projects; your workers run in "+strings.Join(st.Hop.Projects, " or "))
	}
	isolation := p.Isolation
	if isolation == "" {
		isolation = "worktree"
	}
	if isolation != "worktree" && isolation != "shared" {
		return Decision{}, refuse(CodeInvalid, "isolation is worktree or shared")
	}
	// Nothing a bot starts touches a checkout somebody else works in.
	if st.Hop.Caller != nil && !handoff && p.Isolation == "shared" {
		return Decision{}, refuse(CodeInvalid, "A bot's worker runs in its own worktree: leave isolation out")
	}
	// A bot's worker keeps its own worktree whatever the probe found: it is taken in the folder the Home chat runs in,
	// which is no git repository and says nothing about the project the work goes to. A project that is no repository
	// fails the worktree loudly instead of quietly sharing the owner's checkout.
	botWorker := st.Hop.Caller != nil && !handoff
	if (project == "" || p.OutsideGit && p.Environment == "") && isolation == "worktree" && !botWorker {
		isolation = "shared"
	}
	if handoff {
		isolation = IsolationHome
	}
	mode := p.Mode
	if mode == "" {
		mode = "async"
	}
	if mode != "async" && mode != "wait" {
		return Decision{}, refuse(CodeInvalid, "mode is async or wait")
	}
	wake := cmp.Or(p.CompletionWake, "settled_only")
	if wake != "settled_only" && wake != "always" {
		return Decision{}, refuse(CodeInvalid, "completionWake is settled_only or always")
	}
	title := strings.TrimSpace(p.Title)
	if title == "" {
		title = firstWords(p.Brief, 8)
	}
	t := Delegation{TaskID: p.TaskID, ParentID: parent.ID, Title: title, Role: p.Role, Agent: p.Agent, Model: p.Model, Effort: p.Effort, Brief: p.Brief,
		Isolation: isolation, Mode: mode, Status: TaskQueued, Access: access, SteppedDown: stepped, CompletionWake: wake, Delivery: DeliverNone,
		PlacedAuto: p.Environment == "auto", ClientRequestID: p.ClientRequestID, ParentTurn: st.Turn, Environment: p.Environment, HostProject: cmp.Or(named, p.HostProject), RequiresOS: p.RequiresOS, Bot: p.Bot, BotID: st.Hop.Target, Depth: max(parent.Depth, st.HandedDepth) + 1, CreatedAt: st.Now, Goal: p.Goal}
	if t.TaskID == "" {
		t.TaskID = ids.next("task")
	}
	d := Decision{Events: []Event{{parent.ID, "delegation.requested", t.TaskID}}}
	if t.Goal != "" {
		if err := linkGoal(st, cmd, &t, &d); err != nil {
			return Decision{}, err
		}
	}
	running := 0
	for _, c := range st.Children {
		if c.Running() && !c.Home() {
			running++
		}
	}
	switch {
	case handoff:
		// It starts no session of its own, so no limit holds it back: a busy Home chat queues it.
		t.Status = TaskStarting
		d.Effects = append(d.Effects, handoffEffect(t, parent, cmp.Or(st.Hop.From, "a session of your owner's"), st.Hop.Group))
	case botWorker && st.Hop.AskStart:
		// Nothing to wait for in this turn: the owner may take hours to answer.
		t.AwaitsStart, t.Mode = true, "async"
	case running < st.Limits.PerSession && st.Running < st.Limits.PerMac:
		t.Status = TaskStarting
		d.Effects = append(d.Effects, launchEffect(t, parent, st.Hop.Caller != nil))
	}
	d.Delegations = append(d.Delegations, t)
	d.Result = t
	return d, nil
}

// launchEffect is the launch of task t under parent; fromBot says a bot asked for it, so its worktree starts from the
// project's default branch instead of the checkout the parent sits in.
func launchEffect(t Delegation, parent Session, fromBot bool) Effect {
	checkout := "shared"
	if t.Isolation == "worktree" {
		checkout = "worktree"
	}
	project, cwd := parent.Project, parent.Cwd
	// A local task that names its project runs there, not in the parent's checkout.
	if t.Environment == "" && t.HostProject != "" {
		project, cwd = t.HostProject, ""
	}
	e := effect("launch:"+t.TaskID, EffLaunch, LaunchPayload{TaskID: t.TaskID, Parent: parent.ID, Agent: t.Agent, Model: t.Model, Effort: t.Effort, Access: t.Access,
		Prompt: t.Brief, Title: t.Title, Project: project, Cwd: cwd, Checkout: checkout, Depth: parent.Depth + 1, CreatedBy: "agent", Rel: "subagent", Chat: true,
		Env: t.Environment, HostProject: t.HostProject, RequiresOS: t.RequiresOS, Bot: t.Bot, BotID: t.BotID, FromBot: fromBot})
	e.Then, e.Else = CmdDelegateStarted, CmdDelegateFailed
	return e
}

// handoffEffect finds or opens bot t.BotID's Home chat for t; delegation.started then sends it the hand-off's turn.
func handoffEffect(t Delegation, parent Session, from, group string) Effect {
	e := effect("handoff:"+t.TaskID, EffHandoff, HandoffPayload{TaskID: t.TaskID, Parent: parent.ID, BotID: t.BotID, Group: group, Title: t.Title,
		Brief: HandoffText(from, t), Depth: t.Depth})
	e.Then, e.Else = CmdDelegateStarted, CmdDelegateFailed
	return e
}

// HandoffText is the turn a hand-off starts in the receiving bot's Home chat: who sent it, the task, and that the
// turn's reply is the task's result.
func HandoffText(from string, t Delegation) string {
	return fmt.Sprintf("Hand-off from %s (task %s): %s\n\n%s\n\nYour reply to this message goes back to %s as the task's result.", from, t.TaskID, t.Title, t.Brief, from)
}

// botNoThreads is why a bot opens no thread and no fork: its children are its members' runs and its workers.
const botNoThreads = "A bot starts no thread or fork; it hands work to a member of its groups by name with delegate_task, or leaves bot out for a worker"

// hire rules on a delegate command's hand-off from the bot store's verdict, st.Hop. Any session hands work to any bot
// on the host by name, into its Home chat on this Mac; a bot also starts workers that run as itself on a harness its
// owner allows it. A bot
// session the store has no run for hands nothing on (fail closed). "dev", the old worker role, still starts a plain
// child for one release.
func hire(st State, p DelegatePayload) error {
	h := st.Hop
	switch {
	case h.Err != nil:
		return refuse(h.Err.Code, h.Err.Error())
	case h.Caller == nil && st.Session.Bot != "":
		return refuse(CodeForbidden, "This bot session has no run record, so it can't hand work on; tell the owner to restart it")
	case h.Target != "":
		return nil
	case h.Caller == nil && p.Bot != "" && p.Bot != "dev":
		return refuse(botstore.CodeUnknownBot, (&botstore.HopError{Code: botstore.CodeUnknownBot, To: p.Bot}).Error())
	case h.Caller == nil:
		return nil
	case !slices.Contains(workers(h), p.Agent):
		return refuse(CodeInvalid, "Your workers run on "+strings.Join(workers(h), " or ")+", as your owner allows; leave target.agent out or name one of those")
	}
	return nil
}

// workers are the harnesses the calling bot's workers may run on: claude when the store didn't say.
func workers(h Hop) []string {
	if len(h.Workers) == 0 {
		return []string{providers.Claude.ID}
	}
	return h.Workers
}

func firstWords(s string, n int) string {
	w := strings.Fields(s)
	if len(w) > n {
		w = w[:n]
	}
	return strings.Join(w, " ")
}

func task(st State, cmd Command, p TaskPayload, ids *idSeq) (Decision, error) {
	if st.Task == nil {
		return Decision{}, refuse(CodeNotFound, "Unknown task "+p.TaskID)
	}
	t := *st.Task
	switch cmd.Kind {
	case CmdDelegateStart:
		if t.Status != TaskQueued || !t.AwaitsStart {
			return Decision{}, nil
		}
		t.AwaitsStart = false
		return Decision{Delegations: []Delegation{t}, Follow: []Command{{Kind: CmdDelegatePump, Session: t.ParentID}}}, nil
	case CmdDelegateStarted:
		if t.Home() {
			return handedOff(t, p)
		}
		depth := 1
		if st.Parent != nil {
			depth = st.Parent.Depth + 1
		}
		lineage := []Session{{ID: p.ChildID, ParentID: t.ParentID, Relationship: "subagent", Depth: depth, CreatedBy: "agent"}}
		if t.Terminal() {
			// Cancelled while it launched: the child it got is closed.
			return Decision{Lineage: lineage, Effects: []Effect{effect(p.ChildID, EffClose, nil)}}, nil
		}
		t.ChildID, t.Status = p.ChildID, TaskWorking
		if p.Access != "" {
			t.Access = p.Access
		}
		if p.MachineName != "" {
			t.Environment, t.MachineName = p.Environment, p.MachineName
		}
		d := Decision{Delegations: []Delegation{t}, Lineage: lineage, Events: []Event{{t.ParentID, "delegation.started", t.TaskID}}}
		if st.Request != nil {
			// The launcher prompts the child before it returns, so it may have asked while no task named it.
			a := blocked(t, st.Request.ID, st.Request.Payload)
			d.Delegations, d.Follow, d.Effects = a.Delegations, a.Follow, a.Effects
		}
		return d, nil
	case CmdDelegateFailed, CmdDelegateSettle:
		if t.Terminal() || superseded(st, p) {
			return Decision{}, nil
		}
		if cmd.Kind == CmdDelegateFailed {
			d, err := settle(st, t, TaskFailed, "", cmp.Or(p.Error, "The session couldn't start"), false)
			if err == nil {
				goalSettled(st, t, TaskFailed, &d)
			}
			return d, err
		}
		if p.PR != (proto.PRRef{}) {
			t.PR = p.PR
		}
		if p.MachineName != "" {
			t.Environment, t.MachineName = p.Environment, p.MachineName
		}
		if p.Access != "" {
			t.Access = p.Access
		}
		t.ResultBranch, t.Diff = p.ResultBranch, p.Diff
		d, err := settle(st, t, p.Status, p.Summary, p.Error, p.Stopped)
		if err == nil {
			goalSettled(st, t, p.Status, &d)
		}
		return d, err
	case CmdDelegateFollow:
		if !t.Terminal() {
			return Decision{}, nil
		}
		f := t
		f.TaskID, f.Brief, f.Mode, f.Status, f.WorkState, f.Summary, f.Error = ids.next("task"), p.Brief, "async", TaskWorking, "", "", ""
		f.Delivery, f.PendingQuestion, f.ClientRequestID, f.ParentTurn, f.CreatedAt, f.SettledAt, f.Diff = DeliverNone, "", "", 0, st.Now, 0, proto.WorkDiff{}
		return Decision{Delegations: []Delegation{f}, Events: []Event{{t.ParentID, "delegation.requested", f.TaskID}}}, nil
	case CmdDelegateWake:
		if p.CompletionWake != "settled_only" && p.CompletionWake != "always" {
			return Decision{}, refuse(CodeInvalid, "completionWake is settled_only or always")
		}
		t.CompletionWake = p.CompletionWake
		return Decision{Delegations: []Delegation{t}}, nil
	case CmdDelegateWaited:
		// The parent read the result, so no wake still to go out tells it again.
		if !t.Terminal() || !slices.Contains([]string{DeliverWaiting, DeliverPending, DeliverQueued}, t.Delivery) {
			return Decision{}, nil
		}
		t.Delivery = DeliverReturned
		d := Decision{Delegations: []Delegation{t}}
		for _, e := range st.Queue {
			if e.State != EntryPending || e.Origin != OriginWake || !slices.Contains(e.Refs, t.TaskID) {
				continue
			}
			e.Refs = slices.DeleteFunc(slices.Clone(e.Refs), func(id string) bool { return id == t.TaskID })
			if len(e.Refs) == 0 {
				e.State = EntryCancelled
			} else {
				e.Text = WakeText(tasksOf(st.Children, e.Refs))
			}
			d.Queue = append(d.Queue, e)
		}
		return d, nil
	case CmdDelegateCancel:
		if p.Stopped && t.Status == TaskQueued && t.AwaitsStart {
			// The bot was told it would hear of this one, so its owner's no wakes it.
			return settle(st, t, TaskCancelled, "", p.Error, true)
		}
		var d Decision
		for _, x := range st.Subtree {
			if x.Terminal() {
				continue
			}
			// A hand-off is only marked: its Home chat goes on, but a hand-off not yet sent to it is withdrawn.
			wasRunning := x.ChildID != "" && x.Running() && !x.Home()
			if x.Home() && x.ChildID != "" {
				d.Follow = append(d.Follow, NewCommand("", CmdQueueCancelRefs, x.ChildID, EntryPayload{Ref: x.TaskID}))
			}
			x.Status, x.SettledAt = TaskCancelled, st.Now
			x.Delivery = DeliverDisposed
			if x.PendingQuestion != "" {
				d.Follow = append(d.Follow, NewCommand("", CmdQueueCancelRefs, x.ParentID, EntryPayload{Ref: x.PendingQuestion}))
			}
			x.PendingQuestion = ""
			d.Delegations = append(d.Delegations, x)
			if wasRunning {
				d.Effects = append(d.Effects, effect(x.ChildID, EffInterrupt, nil))
			}
			d.Events = append(d.Events, Event{x.ParentID, "delegation.cancelled", x.TaskID})
		}
		if !t.Terminal() {
			goalSettled(st, t, TaskCancelled, &d)
		}
		d.Follow = append(d.Follow, Command{Kind: CmdDelegatePump, Session: t.ParentID})
		d.Result = map[string]any{"cancelled": len(d.Delegations)}
		return d, nil
	}
	return Decision{}, nil
}

// handedOff records that the hand-off found its Home chat, p.ChildID, and sends it the hand-off's turn (p.Brief): at
// once when the chat is idle, else queued behind its turn. The Home is no child of the caller, so no lineage is
// written, and a task cancelled meanwhile sends nothing and closes nothing.
func handedOff(t Delegation, p TaskPayload) (Decision, error) {
	if t.Terminal() {
		return Decision{}, nil
	}
	t.ChildID, t.Status = p.ChildID, TaskWorking
	send := NewCommand("handoff_"+t.TaskID, CmdMessageSend, p.ChildID, SendPayload{Text: p.Brief, Origin: OriginHandoff, Refs: []string{t.TaskID}})
	return Decision{Delegations: []Delegation{t}, Follow: []Command{send}, Events: []Event{{t.ParentID, "delegation.started", t.TaskID}}}, nil
}

// moveHome moves what a Home chat that ends after its turn still has queued to the Home that follows it (to): each
// pending message is withdrawn and queued there in one write, and a queued hand-off's task now answers from there. It
// refuses while a message is on its way to the chat, so the caller tries again once that one has landed, and when to
// can't take them: then they stay.
func moveHome(st State, to string) (Decision, error) {
	if to == "" {
		return Decision{}, refuse(CodeInvalid, "home.move needs the Home chat that follows")
	}
	if slices.ContainsFunc(st.Queue, func(e QueueEntry) bool { return e.State == EntrySending }) {
		return Decision{}, refuse(CodeConflict, "A queued message is on its way to this chat")
	}
	var d Decision
	ord := nextOrd(st.NextQueue)
	for _, e := range st.Queue {
		if e.State != EntryPending && !pausedEntry(e) {
			continue
		}
		switch {
		case st.Next == nil:
			return Decision{}, refuse(CodeNotFound, "Unknown session")
		case st.Next.ClosedAt > 0 || st.Next.Status == "closed":
			return Decision{}, refuse(CodeUnavailable, "The Home chat that follows is closed")
		}
		moved := QueueEntry{ID: e.ID + "@" + to, Session: to, Text: e.Text, Origin: e.Origin, Ord: ord, State: EntryPending, Refs: unpaused(e.Refs), CreatedAt: st.Now}
		if st.NextAsleep {
			moved.State, moved.Refs = EntryHeld, append(moved.Refs, RefPaused)
		}
		ord++
		e.State = EntryCancelled
		d.Queue = append(d.Queue, e, moved)
		d.Events = append(d.Events, Event{to, "queue.added", moved})
		for _, t := range st.Handed {
			if slices.Contains(e.Refs, t.TaskID) {
				t.ChildID = to
				d.Delegations = append(d.Delegations, t)
			}
		}
	}
	if len(d.Queue) > 0 {
		d.Follow = []Command{{Kind: CmdQueueDrain, Session: to}}
	}
	return d, nil
}

// superseded says the child has a next turn, begun or queued, which settles the task instead.
func superseded(st State, p TaskPayload) bool {
	return p.Turn != 0 && (st.ChildTurn != p.Turn || st.ChildQueued)
}

// settle publishes t's result once and decides how the parent hears of it. A
// cancelled task wakes it only when the child was stopped, or for an "always" wake.
func settle(st State, t Delegation, status, summary, errText string, stopped bool) (Decision, error) {
	if status != TaskCompleted && status != TaskFailed && status != TaskCancelled {
		return Decision{}, refuse(CodeInvalid, "Bad settle status "+status)
	}
	t.Status, t.Summary, t.Error, t.SettledAt, t.PendingQuestion = status, summary, errText, st.Now, ""
	d := Decision{Events: []Event{{t.ParentID, "delegation.settled", map[string]string{"taskId": t.TaskID, "status": status}}}}
	wakes := status != TaskCancelled || t.CompletionWake == "always" || stopped
	switch {
	case t.Delivery == DeliverDisposed || !wakes:
	case t.Mode == "wait" && st.Parent != nil && st.Parent.Busy():
		t.Delivery = DeliverWaiting
	default:
		t.Delivery = DeliverPending
		d.Follow = append(d.Follow, Command{Kind: CmdWakeDeliver, Session: t.ParentID})
	}
	d.Delegations = append(d.Delegations, t)
	d.Follow = append(d.Follow, Command{Kind: CmdDelegatePump, Session: t.ParentID})
	return d, nil
}

// macFull refuses a session an agent starts once agents run the Mac's limit.
func macFull(st State) error {
	if st.Running >= st.Limits.PerMac {
		return refuse(CodeConflict, fmt.Sprintf("Agents already run %d sessions on this "+machine.Word+"; start more once some settle", st.Limits.PerMac))
	}
	return nil
}

// pump starts the session's queued delegations as far as the limits allow.
func pump(st State, cmd Command) (Decision, error) {
	if st.Session == nil || st.Session.ClosedAt > 0 {
		return Decision{}, nil
	}
	running := 0
	for _, c := range st.Children {
		if c.Running() && !c.Home() {
			running++
		}
	}
	var d Decision
	mac := st.Running
	for _, c := range st.Children {
		if c.Status != TaskQueued || c.AwaitsStart || c.Home() || running >= st.Limits.PerSession || mac >= st.Limits.PerMac {
			continue
		}
		c.Status = TaskStarting
		running++
		mac++
		d.Delegations = append(d.Delegations, c)
		d.Effects = append(d.Effects, launchEffect(c, *st.Session, st.Hop.Caller != nil))
	}
	return d, nil
}

// wakeReports bounds the reports a wake carries, shared among its tasks.
const wakeReports = 16 << 10

// WakeText is the message that wakes a parent, with each task's report.
func WakeText(tasks []Delegation) string {
	ids := make([]string, len(tasks))
	quoted := make([]string, len(tasks))
	for i, t := range tasks {
		ids[i], quoted[i] = t.TaskID, strconv.Quote(t.TaskID)
	}
	var b strings.Builder
	if len(tasks) == 1 {
		fmt.Fprintf(&b, "Delegated task %s reached a terminal state. Its result follows; task_status with taskIds [%s] reads it again.", ids[0], quoted[0])
	} else {
		fmt.Fprintf(&b, "Delegated tasks %s reached a terminal state. Their results follow; task_status with taskIds [%s] reads them again.", strings.Join(ids, ", "), strings.Join(quoted, ", "))
	}
	for _, t := range tasks {
		fmt.Fprintf(&b, "\n\n%s (%q) %s", t.TaskID, t.Title, t.Status)
		if t.ResultBranch != "" {
			fmt.Fprintf(&b, " · Branch %s", t.ResultBranch)
		}
		if t.Error != "" {
			fmt.Fprintf(&b, " (%s)", t.Error)
		}
		report := strings.TrimSpace(t.Summary)
		if report == "" {
			b.WriteString(", with no report.")
			continue
		}
		b.WriteString(":\n")
		if limit := wakeReports / len(tasks); len(report) > limit {
			cut := limit
			for cut > 0 && !utf8.RuneStart(report[cut]) {
				cut--
			}
			report = report[:cut] + "\n[Cut short; task_status has the whole report.]"
		}
		b.WriteString(report)
	}
	return b.String()
}

// tasksOf is the delegations among children that ids name, in the order ids name them.
func tasksOf(children []Delegation, ids []string) []Delegation {
	var out []Delegation
	for _, id := range ids {
		if i := slices.IndexFunc(children, func(t Delegation) bool { return t.TaskID == id }); i >= 0 {
			out = append(out, children[i])
		}
	}
	return out
}

// deliver wakes the parent for every delegation whose wake is due. A wake
// still queued takes the newcomers, so siblings that settle before it is sent
// share one.
func deliver(st State, cmd Command, ids *idSeq) (Decision, error) {
	if st.Session == nil || st.Session.ClosedAt > 0 {
		return Decision{}, nil
	}
	var due []Delegation
	for _, t := range st.Children {
		if t.Delivery == DeliverPending {
			due = append(due, t)
		}
	}
	if len(due) == 0 {
		return Decision{}, nil
	}
	var d Decision
	var taskIDs, childIDs, titles, agents []string
	var prs []proto.DeliveryPR
	outcome := "done"
	for _, t := range due {
		taskIDs, childIDs, titles, agents = append(taskIDs, t.TaskID), append(childIDs, t.ChildID), append(titles, t.Title), append(agents, t.Agent)
		if t.PR != (proto.PRRef{}) {
			prs = append(prs, proto.DeliveryPR{TaskID: t.TaskID, PRRef: t.PR})
		}
		if t.Status == TaskFailed {
			outcome = "failed"
		}
	}
	d.Effects = append(d.Effects, effect(st.Session.ID, EffDelivery, DeliveryPayload{TaskIDs: taskIDs, ChildIDs: childIDs, Outcome: outcome, Titles: titles, Agents: agents, PRs: prs}))
	for _, e := range st.Queue {
		if e.State == EntryPending && e.Origin == OriginWake {
			all := append(slices.Clone(e.Refs), taskIDs...)
			e.Refs, e.Text = all, WakeText(tasksOf(st.Children, all))
			d.Queue = append(d.Queue, e)
			for _, t := range due {
				t.Delivery = DeliverQueued
				d.Delegations = append(d.Delegations, t)
			}
			return d, nil
		}
	}
	sent, err := send(st, Command{ID: cmd.ID, Kind: CmdMessageSend, Session: st.Session.ID}, SendPayload{Text: WakeText(due), Origin: OriginWake, Refs: taskIDs}, ids)
	if err != nil {
		return Decision{}, err
	}
	state := DeliverDelivered
	if q, _ := sent.Result.(map[string]any); q["queued"] == true {
		state = DeliverQueued
	}
	for _, t := range due {
		t.Delivery = state
		d.Delegations = append(d.Delegations, t)
	}
	d.Queue = append(d.Queue, sent.Queue...)
	d.Effects = append(d.Effects, sent.Effects...)
	d.Follow = append(d.Follow, sent.Follow...)
	d.Events = append(d.Events, sent.Events...)
	return d, nil
}

// parentIdle switches a wait whose parent turn ended to a wake, and marks
// queued wakes that went out as delivered.
func parentIdle(st State, cmd Command) (Decision, error) {
	var d Decision
	wake := false
	for _, t := range st.Children {
		if t.Terminal() && t.Delivery == DeliverWaiting {
			t.Delivery = DeliverPending
			d.Delegations = append(d.Delegations, t)
			wake = true
		}
	}
	if wake {
		d.Follow = append(d.Follow, Command{Kind: CmdWakeDeliver, Session: cmd.Session})
	}
	d.Follow = append(d.Follow, Command{Kind: CmdQueueDrain, Session: cmd.Session})
	return d, nil
}

func organize(st State, cmd Command, p OrganizePayload) (Decision, error) {
	if st.Session == nil {
		return Decision{}, refuse(CodeNotFound, "Unknown session")
	}
	switch p.Action {
	case "pin", "unpin":
		return Decision{Effects: []Effect{effect(cmd.Session, EffPin, map[string]bool{"pinned": p.Action == "pin"})}}, nil
	case "mark_unread":
		return Decision{Effects: []Effect{effect(cmd.Session, EffMarkUnread, nil)}}, nil
	case "archive":
		d := Decision{Archive: []string{cmd.Session}}
		if st.Session.ClosedAt == 0 {
			d.Effects = append(d.Effects, effect(cmd.Session, EffClose, nil))
		}
		return d, nil
	case "snooze", "settle":
		return Decision{}, refuse(CodeUnsupported, p.Action+" isn't supported in Zoes")
	}
	return Decision{}, refuse(CodeInvalid, "action is pin, unpin, mark_unread or archive")
}

// HoldCap is how long an agent-declared background task keeps its session Working at most.
const HoldCap = 6 * 60 * 60 * 1000

func hold(st State, cmd Command, p HoldPayload) (Decision, error) {
	if err := live(st); err != nil {
		return Decision{}, err
	}
	if st.Session.Agent != "claude" && st.Session.Agent != "opencode" {
		return Decision{}, refuse(CodeUnsupported, "Only Claude and OpenCode declare background work")
	}
	d := Decision{}
	if !p.Waiting {
		d.Unhold = append(d.Unhold, st.Held...)
		d.Effects = append(d.Effects, effect(cmd.Session, EffHold, HoldPayload{Waiting: false}))
		d.Result = map[string]any{"matched": st.Held}
		return d, nil
	}
	d.Hold = p.TaskIDs
	d.Effects = append(d.Effects, effect(cmd.Session, EffHold, p))
	d.Result = map[string]any{"matched": p.TaskIDs}
	return d, nil
}

func transfer(st State, cmd Command, p TransferPayload, ids *idSeq) (Decision, error) {
	switch cmd.Kind {
	case CmdTransferStarted:
		if st.Session == nil {
			return Decision{}, nil
		}
		return Decision{Transfers: []Transfer{{ID: p.TransferID, Source: cmd.Session, Target: p.TargetID, Kind: "fork", SourcePoint: p.SourcePoint, State: "done", CreatedAt: st.Now}},
			Lineage: []Session{{ID: p.TargetID, ParentID: cmd.Session, Relationship: "fork", Depth: st.Session.Depth, CreatedBy: "agent"}}}, nil
	case CmdTransferFork:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		s := *st.Session
		if s.Bot != "" {
			return Decision{}, refuse(CodeInvalid, botNoThreads)
		}
		agent := cmp.Or(p.Agent, s.Agent)
		if !st.Target.Known {
			return Decision{}, refuse(CodeInvalid, "Unknown agent "+agent)
		}
		access, _, err := Access(s.Access, st.Target)
		if err != nil {
			return Decision{}, err
		}
		if err := macFull(st); err != nil {
			return Decision{}, err
		}
		id := ids.next("xfer")
		checkout := "shared"
		if p.Isolation == "worktree" && s.Project != "" {
			checkout = "worktree"
		}
		lp := LaunchPayload{TransferID: id, Parent: s.ID, Agent: agent, Model: p.Model, Access: access, Prompt: p.Prompt, Title: cmp.Or(p.Title, s.Title), Project: s.Project, Cwd: s.Cwd,
			Checkout: checkout, Depth: s.Depth, CreatedBy: "agent", Rel: "fork", Chat: true}
		if p.Native && agent == s.Agent && s.Conversation != "" {
			lp.Fork = s.ID
		} else {
			lp.Context = p.Context
		}
		e := effect("launch:"+id, EffForkLaunch, lp)
		e.Then = CmdTransferStarted
		return Decision{Transfers: []Transfer{{ID: id, Source: s.ID, Kind: "fork", SourcePoint: p.SourcePoint, State: "starting", CreatedAt: st.Now}}, Effects: []Effect{e},
			Result: map[string]any{"transferId": id, "status": "starting", "native": lp.Fork != ""}}, nil
	case CmdTransferMerge:
		if err := live(st); err != nil {
			return Decision{}, err
		}
		if st.Other == nil || st.Other.ClosedAt > 0 {
			return Decision{}, refuse(CodeNotFound, "Unknown or closed target session")
		}
		if !st.Related || st.Other.Project != st.Session.Project {
			return Decision{}, refuse(CodeForbidden, "merge_back goes only to a related session (parent, child, fork or source) in the same project")
		}
		if strings.TrimSpace(p.Context) == "" {
			return Decision{}, refuse(CodeInvalid, "Nothing to merge back since the split")
		}
		id := ids.next("xfer")
		d := Decision{Transfers: []Transfer{{ID: id, Source: st.Session.ID, Target: st.Other.ID, Kind: "merge_back", State: "done", CreatedAt: st.Now}},
			Result: map[string]any{"transferId": id, "status": "sent"}}
		d.Follow = append(d.Follow, NewCommand("", CmdMessageSend, st.Other.ID, SendPayload{Text: p.Context, Origin: OriginContext}))
		return d, nil
	}
	return Decision{}, nil
}
