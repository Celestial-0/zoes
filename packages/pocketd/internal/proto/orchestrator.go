package proto

// CapOrchestrator: agent.delegations, delegation.update, queue verbs and
// delivery timeline items.
const CapOrchestrator = "orchestrator.v1"

// DelegationRef is a child session's delegation, on its AgentSummary.
type DelegationRef struct {
	TaskID    string `json:"taskId"`
	Status    string `json:"status"`
	WorkState string `json:"workState,omitempty"`
}

// Delegation is one session a chat delegated to, as its panel shows it.
type Delegation struct {
	MachineName  string `json:"machineName,omitempty"`
	PlacedAuto   bool   `json:"placedAuto,omitempty"`
	ResultBranch string `json:"resultBranch,omitempty"`
	TaskID       string `json:"taskId"`
	ParentID     string `json:"parentId"`
	ChildID      string `json:"childId,omitempty"`
	Title        string `json:"title"`
	Agent        string `json:"agent"`
	Model        string `json:"model,omitempty"`
	Status       string `json:"status"` // queued starting working completed failed cancelled
	Summary      string `json:"summary,omitempty"`
	Error        string `json:"error,omitempty"`
	Question     string `json:"question,omitempty"`
	CreatedAt    int64  `json:"createdAt"`
	SettledAt    int64  `json:"settledAt,omitempty"`

	// EnvironmentID is the host a task runs on; its ChildID then carries that host's tag.
	EnvironmentID string `json:"environmentId,omitempty"`
	// PR is the pull request a worker had opened when its task completed.
	PR PRRef `json:"pr,omitzero"`

	// Steps are the worker's latest, at most MaxSteps, oldest first. Earlier are how many came before them and Total
	// how many there are: those left after Steps are still to do.
	Steps   []WorkStep `json:"steps,omitempty"`
	Earlier int        `json:"earlier,omitempty"`
	Total   int        `json:"total,omitempty"`
	// Branch is the worker's; Diff what it changed there, once its task settled.
	Branch string    `json:"branch,omitempty"`
	Diff   *WorkDiff `json:"diff,omitempty"`
	// QueuedFor is why a queued task waits: QueuedForSlot or QueuedForStart.
	QueuedFor string `json:"queuedFor,omitempty"`
	// Ask is the permission the worker waits on, answered with permission.resolve.
	Ask *WorkAsk `json:"ask,omitempty"`
	// Goal is the request the task works toward, shared by every task of it.
	Goal *BotGoal `json:"goal,omitempty"`
}

// BotGoal is one request an owner made of a bot, followed across its workers and hand-offs.
type BotGoal struct {
	ID       string             `json:"id"`
	Text     string             `json:"text"`
	Owner    string             `json:"owner,omitempty"` // the bot that answers for it, by id
	State    string             `json:"state"`           // open done closed
	Blocker  string             `json:"blocker,omitempty"`
	NeedsYou string             `json:"needsYou,omitempty"`
	Next     string             `json:"next,omitempty"`
	Retries  int                `json:"retries,omitempty"`
	Attempts int                `json:"attempts,omitempty"`
	Criteria []BotGoalCriterion `json:"criteria,omitempty"`
}

// BotGoalCriterion is a criterion with its latest result. Status is unchecked, passed, failed or unverified; Previous is
// the result before it, as a retry's before and after.
type BotGoalCriterion struct {
	Text     string `json:"text"`
	Verify   bool   `json:"verify,omitempty"`
	Status   string `json:"status"`
	Previous string `json:"previous,omitempty"`
	Stale    bool   `json:"stale,omitempty"`
	Claim    bool   `json:"claim,omitempty"`
	How      string `json:"how,omitempty"`
	Evidence string `json:"evidence,omitempty"`
	Revision string `json:"revision,omitempty"`
	Reason   string `json:"reason,omitempty"`
	Next     string `json:"next,omitempty"`
}

const (
	QueuedForSlot  = "slot"
	QueuedForStart = "start"
)

const MaxSteps = 5

// WorkStep is an entry of a worker's task list, or a tool it ran when it keeps none.
type WorkStep struct {
	Text  string `json:"text"`
	State string `json:"state"` // done cur todo fail
}

type WorkDiff struct {
	Additions int `json:"additions"`
	Deletions int `json:"deletions"`
	Files     int `json:"files"`
}

// WorkAsk's Command is the shell command it wants to run, else what the tool would do in words.
type WorkAsk struct {
	RequestID string `json:"requestId"`
	AgentID   string `json:"agentId"`
	Command   string `json:"command"`
}

type PRRef struct {
	Repo   string `json:"repo"` // owner/name
	Number int    `json:"number"`
}

type DeliveryPR struct {
	TaskID string `json:"taskId"`
	PRRef
}

type AgentDelegations struct {
	Type    string       `json:"type"`
	ID      string       `json:"id"`
	AgentID string       `json:"agentId"`
	Items   []Delegation `json:"items"`
}

func NewAgentDelegations(id, agentID string, items []Delegation) AgentDelegations {
	if items == nil {
		items = []Delegation{}
	}
	return AgentDelegations{"agent.delegations", id, agentID, items}
}

type DelegationUpdate struct {
	Type       string     `json:"type"`
	AgentID    string     `json:"agentId"`
	Delegation Delegation `json:"delegation"`
}

func NewDelegationUpdate(agentID string, d Delegation) DelegationUpdate {
	return DelegationUpdate{"delegation.update", agentID, d}
}

// Delivery is a timeline item: what pocketd told the parent about its children.
type Delivery struct {
	TaskIDs  []string `json:"taskIds"`
	ChildIDs []string `json:"childIds"`
	Titles   []string `json:"titles"`
	Agents   []string `json:"agents"`
	Outcome  string   `json:"outcome"` // done failed asks
	Question string   `json:"question,omitempty"`
	// PRs are the tasks above that opened a pull request.
	PRs []DeliveryPR `json:"prs,omitempty"`
}

// ConnectorRequest is a timeline item: a card where a bot asks its owner for a connector.
type ConnectorRequest struct {
	Name   string `json:"name"`
	Reason string `json:"reason"`
}

// MaxSentFile is the most a file a bot sends may hold.
const MaxSentFile = 8 << 20

// SentFile is a timeline item: a file a bot sent its owner, read with bot.attachment.
type SentFile struct {
	BotID  string `json:"botId"`
	FileID string `json:"fileId"`
	Name   string `json:"name"`
	Size   int64  `json:"size"`
}

// The answers of an Ask. AnswerGone is one nobody gave: the turn ended or pocketd restarted first.
const (
	AnswerOnce   = "once"
	AnswerAlways = "always"
	AnswerDenied = "denied"
	AnswerGone   = "gone"
)

// Ask is a timeline item: a permission a bot asks its owner for, answered with permission.resolve while Answer is empty.
type Ask struct {
	RequestID string     `json:"requestId"`
	ToolName  string     `json:"toolName"`
	Detail    ToolDetail `json:"detail"`
	Answer    string     `json:"answer,omitempty"`
	// Of is its place among the asks open in the chat, when several are.
	Of *AskPlace `json:"of,omitempty"`
}

type AskPlace struct {
	N     int `json:"n"`
	Total int `json:"total"`
}

// Handoff is a timeline item: work a bot handed to bot To, stopped with bot.worker.stop.
type Handoff struct {
	TaskID    string `json:"taskId"`
	To        string `json:"to"`
	Brief     string `json:"brief"`
	State     string `json:"state"`
	StartedAt int64  `json:"startedAt"`
}

const (
	HandoffWorking = "working"
	HandoffDone    = "done"
	HandoffFailed  = "failed"
	HandoffStopped = "stopped"
)

const (
	ViaHandoff = "handoff"
	ViaReport  = "report"
)

// Via marks an item another bot sent: the user item a hand-off started, or the report it sent back. From is that
// bot's id, TaskID the hand-off it is of, and Brief what that asked.
type Via struct {
	Kind   string `json:"kind"`
	From   string `json:"from"`
	TaskID string `json:"taskId,omitempty"`
	Brief  string `json:"brief,omitempty"`
}

type BotAttachment struct {
	Type   string `json:"type"`
	ID     string `json:"id"`
	BotID  string `json:"botId"`
	FileID string `json:"fileId"`
	Name   string `json:"name"`
	Data   []byte `json:"data"`
}

// QueueEntry is a message waiting for its session's turn to end.
type QueueEntry struct {
	ID     string  `json:"id"`
	Text   string  `json:"text"`
	Origin string  `json:"origin"` // user wake question context
	State  string  `json:"state"`  // pending sending held
	Order  float64 `json:"order"`
}

type QueueList struct {
	Type    string       `json:"type"`
	ID      string       `json:"id,omitempty"`
	AgentID string       `json:"agentId"`
	Entries []QueueEntry `json:"entries"`
}

func NewQueueList(id, agentID string, entries []QueueEntry) QueueList {
	if entries == nil {
		entries = []QueueEntry{}
	}
	return QueueList{"queue.list", id, agentID, entries}
}

func NewQueueUpdate(agentID string, entries []QueueEntry) QueueList {
	q := NewQueueList("", agentID, entries)
	q.Type = "queue.update"
	return q
}

// orchestratorVerb reads agent.delegations and the queue verbs.
func orchestratorVerb(f fields, m *ClientMessage) (handled, ok bool) {
	switch m.Type {
	case "agent.delegations", "queue.list":
		return true, f.get("agentId", &m.AgentID)
	case "queue.cancel", "queue.send_now":
		return true, f.get("agentId", &m.AgentID) && f.get("entryId", &m.EntryID) && m.EntryID != ""
	case "queue.edit":
		return true, f.get("agentId", &m.AgentID) && f.get("entryId", &m.EntryID) && m.EntryID != "" && f.get("text", &m.Text) && m.Text != ""
	case "queue.reorder":
		return true, f.get("agentId", &m.AgentID) && f.get("entryId", &m.EntryID) && m.EntryID != "" && f.optionalString("before", &m.Before)
	}
	return false, false
}
