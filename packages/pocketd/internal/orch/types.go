package orch

import (
	"encoding/json"
	"errors"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

const (
	CmdMessageSend     = "message.send"
	CmdTurnInterrupt   = "turn.interrupt"
	CmdTurnSendNow     = "turn.send_now"
	CmdSessionStop     = "session.stop"
	CmdSessionClose    = "session.close"
	CmdSessionCreate   = "session.create"
	CmdSessionStart    = "session.start"
	CmdSessionLaunched = "session.launched"
	CmdSessionRename   = "session.rename"
	CmdSessionRetitle  = "session.retitle"
	CmdSessionConfig   = "session.configure"
	CmdSessionSettings = "session.settings"
	CmdSessionOrganize = "session.organize"
	CmdQueueEdit       = "queue.edit"
	CmdQueueCancel     = "queue.cancel"
	CmdQueueCancelRefs = "queue.cancel_refs"
	// CmdHomeMove moves what a Home chat that ends after its turn still has queued to the Home that follows it.
	CmdHomeMove     = "home.move"
	CmdQueueReorder = "queue.reorder"
	CmdQueueSendNow = "queue.send_now"
	CmdQueueDrain   = "queue.drain"
	// CmdQueueRelease sends on what a paused bot's Home chat held, once the bot wakes.
	CmdQueueRelease    = "queue.release"
	CmdQueueSent       = "queue.sent"
	CmdQueueUnsent     = "queue.unsent"
	CmdRequestOpen     = "request.open"
	CmdRequestClose    = "request.close"
	CmdRequestAnswer   = "request.answer"
	CmdDelegate        = "delegation.request"
	CmdDelegateStarted = "delegation.started"
	CmdDelegateFailed  = "delegation.launch_failed"
	CmdDelegateSettle  = "delegation.settle"
	// CmdDelegateStart lets a task its owner held start: it queues for a slot like any other.
	CmdDelegateStart   = "delegation.start"
	CmdDelegateFollow  = "delegation.follow_up"
	CmdDelegateCancel  = "delegation.cancel"
	CmdDelegateWake    = "delegation.wake_policy"
	CmdDelegatePump    = "delegation.pump"
	CmdDelegateWaited  = "delegation.waited"
	CmdWakeDeliver     = "wake.deliver"
	CmdParentIdle      = "parent.idle"
	CmdTransferFork    = "transfer.fork"
	CmdTransferStarted = "transfer.started"
	CmdTransferMerge   = "transfer.merge_back"
	CmdBackgroundHold  = "background.hold"
	CmdWorkflowStop    = "workflow.stop"
	CmdGoalOpen        = "goal.open"
	CmdGoalCheck       = "goal.check"
	CmdGoalRetry       = "goal.retry"
	CmdGoalUpdate      = "goal.update"
)

const (
	EffLaunch     = "agent.launch"
	EffCreate     = "agent.create"
	EffTurnStart  = "turn.start"
	EffInterrupt  = "turn.interrupt"
	EffSendNow    = "turn.send_now"
	EffAnswer     = "request.answer"
	EffClose      = "agent.close"
	EffRename     = "session.rename"
	EffNaming     = "naming.run"
	EffConfigure  = "session.configure"
	EffSettings   = "session.settings"
	EffPin        = "session.pin"
	EffMarkUnread = "session.mark_unread"
	EffDelivery   = "delivery.record"
	EffHold       = "background.hold"
	EffStopTask   = "stop_task"
	EffForkLaunch = "fork.launch"
	// EffHandoff finds or opens a bot's Home chat for a hand-off (HandoffPayload); its result names the Home's agent.
	EffHandoff = "handoff.home"
	// EffFollow is a command a decision set off, kept with it so Recover runs it if pocketd died first; it is
	// never claimed.
	EffFollow = "command.follow"
)

const (
	CodeInvalid       = "invalid_request"
	CodeNotFound      = "not_found"
	CodeForbidden     = "forbidden"
	CodeConflict      = "conflict"
	CodeUnsupported   = "unsupported"
	CodeDepthExceeded = "depth_exceeded"
	CodeUnavailable   = "unavailable"
)

// Failure is a refused command; Code is one of the codes above.
type Failure struct{ Code, Message string }

func (f *Failure) Error() string { return f.Message }

func refuse(code, message string) error { return &Failure{Code: code, Message: message} }

// AsFailure is err's Failure, or an invalid_request one.
func AsFailure(err error) *Failure {
	var f *Failure
	if errors.As(err, &f) {
		return f
	}
	return &Failure{Code: CodeInvalid, Message: err.Error()}
}

// Command is one intent. ID makes it idempotent: the same ID commits once.
type Command struct {
	AccessCeiling string          `json:"accessCeiling,omitempty"`
	ID            string          `json:"id"`
	Kind          string          `json:"kind"`
	Session       string          `json:"session"`
	Payload       json.RawMessage `json:"payload,omitempty"`
}

func NewCommand(id, kind, session string, payload any) Command {
	b, _ := json.Marshal(payload)
	return Command{ID: id, Kind: kind, Session: session, Payload: b}
}

// Effect is one side effect the worker runs for a session's lane. Key is the
// idempotency key the agent sees.
type Effect struct {
	ID      int64           `json:"id"`
	Lane    string          `json:"lane"`
	Kind    string          `json:"kind"`
	Payload json.RawMessage `json:"payload"`
	Command string          `json:"command"`
	// Then is the command the engine runs with the effect's result once it is done; Else once it failed.
	Then string `json:"then,omitempty"`
	Else string `json:"else,omitempty"`
}

func effect(lane, kind string, payload any) Effect {
	b, _ := json.Marshal(payload)
	return Effect{Lane: lane, Kind: kind, Payload: b}
}

type Event struct {
	Session string
	Kind    string
	Payload any
}

// Session is the projection of one session the rules read.
type Session struct {
	ID, Project, Worktree, Cwd, Branch, Agent, Access, Model, Effort string
	Status, Title, Origin, ParentID, Relationship, CreatedBy         string
	Conversation, Terminal, Error                                    string
	Depth                                                            int
	Chat, Pinned, Failed, Archived                                   bool
	// Bot is the role the session runs as; empty for one that is no bot. Only a live session has it.
	Bot                            string
	ClosedAt, CreatedAt, UpdatedAt int64
	Recap                          proto.Recap
}

func (s Session) Busy() bool { return s.Status == "working" || s.Status == "needsYou" }

const (
	TaskQueued    = "queued"
	TaskStarting  = "starting"
	TaskWorking   = "working"
	TaskCompleted = "completed"
	TaskFailed    = "failed"
	TaskCancelled = "cancelled"
)

const (
	DeliverNone      = "none"
	DeliverWaiting   = "waiting" // a wait-mode parent reads it through its wait
	DeliverPending   = "pending" // a wake is due
	DeliverQueued    = "queued"  // in a wake entry not yet sent
	DeliverDelivered = "delivered"
	DeliverReturned  = "returned" // a wait returned it
	DeliverDisposed  = "disposed" // a Stop or cancel dropped the wake for good
)

type Delegation struct {
	MachineName     string `json:"machineName,omitempty"`
	PlacedAuto      bool   `json:"placedAuto,omitempty"`
	ResultBranch    string `json:"resultBranch,omitempty"`
	TaskID          string `json:"taskId"`
	ParentID        string `json:"parentId"`
	ParentTurn      int64  `json:"parentTurn,omitempty"`
	ChildID         string `json:"childId,omitempty"`
	Title           string `json:"title"`
	Role            string `json:"role,omitempty"`
	Agent           string `json:"agent"`
	Model           string `json:"model,omitempty"`
	Effort          string `json:"effort,omitempty"`
	Brief           string `json:"brief"`
	Isolation       string `json:"isolation"`
	Mode            string `json:"mode"`
	Status          string `json:"status"`
	WorkState       string `json:"workState,omitempty"`
	Summary         string `json:"summary,omitempty"`
	Error           string `json:"error,omitempty"`
	Access          string `json:"access"`
	SteppedDown     string `json:"steppedDown,omitempty"`
	CompletionWake  string `json:"completionWake"`
	Delivery        string `json:"delivery"`
	PendingQuestion string `json:"pendingQuestion,omitempty"`
	ClientRequestID string `json:"clientRequestId,omitempty"`
	Environment     string `json:"environmentId,omitempty"`
	HostProject     string `json:"hostProject,omitempty"`
	RequiresOS      string `json:"requiresOs,omitempty"`
	// Bot is the member name the caller gave, or for a task from before bots had ids the role the
	// child was hired as; empty for one that is no Bot.
	Bot string `json:"bot,omitempty"`
	// BotID is the bot the child runs as, by bots.id: the member a bot handed the job to. Empty for a worker (it
	// runs as its parent's bot) and for a child that is no bot.
	BotID string `json:"botId,omitempty"`
	// Depth is how many hand-offs deep the job is: the depth of the hand-off behind the caller's turn (or the caller's
	// session depth) plus one. Recorded, never capped.
	Depth     int         `json:"depth,omitempty"`
	CreatedAt int64       `json:"createdAt"`
	SettledAt int64       `json:"settledAt,omitempty"`
	PR        proto.PRRef `json:"pr,omitzero"`
	// Diff is what the worker changed on its branch, once settled.
	Diff proto.WorkDiff `json:"diff,omitzero"`
	// AwaitsStart holds a queued task back until its owner says Start.
	AwaitsStart bool `json:"awaitsStart,omitempty"`
	// Goal is the goal the task works toward, by id; "" for none.
	Goal string `json:"goal,omitempty"`
}

func (d Delegation) Terminal() bool {
	return d.Status == TaskCompleted || d.Status == TaskFailed || d.Status == TaskCancelled
}

func (d Delegation) Running() bool { return d.Status == TaskStarting || d.Status == TaskWorking }

// Home says the task is a hand-off to a bot's Home chat: its child is that long-lived chat, which is no child of the
// caller, never closed or interrupted for the task, and settles it by the turn the hand-off started.
func (d Delegation) Home() bool { return d.Isolation == IsolationHome }

// IsolationHome is a hand-off's isolation: it runs in the receiving bot's Home chat.
const IsolationHome = "home"

const (
	OriginUser     = "user"
	OriginWake     = "wake"
	OriginQuestion = "question"
	OriginContext  = "context"
	// OriginHandoff is a hand-off's turn in the receiving bot's Home chat; its refs name the task.
	OriginHandoff = "handoff"
	// OriginTicket is a bot's wake about a ticket it filed: a queued one, which a delegation's delivery leaves as it is.
	OriginTicket = "ticket"

	// RefPaused marks an entry held because the bot was paused, apart from one a Stop held.
	RefPaused = "paused"
	// RefFollowUp marks a bot's message to a session under it: the turn it starts is a follow-up of the session's
	// settled task, as one of the user's is.
	RefFollowUp = "follow-up"

	EntryPending   = "pending"
	EntrySending   = "sending"
	EntrySent      = "sent"
	EntryCancelled = "cancelled"
	EntryHeld      = "held"
)

type QueueEntry struct {
	ID        string   `json:"id"`
	Session   string   `json:"agentId"`
	Text      string   `json:"text"`
	Origin    string   `json:"origin"`
	Ord       float64  `json:"order"`
	State     string   `json:"state"`
	Refs      []string `json:"refs,omitempty"`
	CreatedAt int64    `json:"createdAt"`
}

type Request struct {
	ClosedAt  int64           `json:"-"`
	Outcome   string          `json:"-"`
	Choice    string          `json:"-"`
	ID        string          `json:"id"`
	Session   string          `json:"agentId"`
	Kind      string          `json:"kind"`
	Payload   json.RawMessage `json:"payload"`
	State     string          `json:"state"`
	CreatedAt int64           `json:"createdAt"`
}

type Transfer struct {
	ID          string `json:"id"`
	Source      string `json:"sourceId"`
	Target      string `json:"targetId,omitempty"`
	Kind        string `json:"kind"`
	SourcePoint int64  `json:"sourcePoint,omitempty"`
	State       string `json:"state"`
	CreatedAt   int64  `json:"createdAt"`
}

// Limits bound delegation, as Settings sets them.
type Limits struct {
	Depth      int `json:"depth"`
	PerSession int `json:"perSession"`
	PerMac     int `json:"perMac"`
}

var DefaultLimits = Limits{Depth: 3, PerSession: 6, PerMac: 12}

// Hop is the bot store's verdict on a delegate command's hand-off, which Engine.Bots loads.
type Hop struct {
	Caller *botstore.Run      // the calling session's run; nil: the session is no bot
	Target string             // bot id the name resolved to; "" = a worker ("dev" or omitted)
	Group  string             // the shared group the job comes through
	Err    *botstore.HopError // the chain check's refusal; nil allows the hop
	Root   string             // the chain root's agent id, where a refusal's Needs you goes
	From   string             // the caller's bot name, which the hand-off's turn names; "" for a session that is no bot
	// Project is the calling bot's project as the path of its main checkout, where its workers' worktrees are made;
	// "" for a bot of no project (it must name one) and for a session that is no bot. The bot's own Home chat runs in
	// its folder, so the session's project never says where its code work goes.
	Project string
	// Projects are all the calling bot's projects, by the same paths; its workers go to none other. Empty for a bot of
	// no project, which may name any.
	Projects []string
	// AskStart says the bot's owner starts each new worker themselves.
	AskStart bool
	// Workers are the harnesses the calling bot's workers may run on; none for a session that is no bot.
	Workers []string
	// Away says the target bot runs on another computer, whose store a goal can't reach.
	Away bool
}

// accessRank orders access from narrowest to broadest; settings is ask.
var accessRank = map[string]int{"settings": 0, "ask": 0, "edits": 1, "auto": 2, "full": 3}

// Broader says whether access a lets more happen without asking than b.
func Broader(a, b string) bool { return accessRank[a] > accessRank[b] }
