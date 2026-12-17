// Package proto mirrors packages/protocol (TypeScript). The golden files in
// testdata are the contract: packages/protocol decodes them too.
package proto

import (
	"encoding/json"
	"errors"

	"pocketd/internal/bots"
)

const (
	MinVersion       = 3
	MaxVersion       = 3
	ToolOutputLimit  = 64 * 1024
	DiffPreviewLines = 24
	DiffLineChars    = 160
)

// AgentSummary.Restore says how an Agent came back after a pocketd restart.
const (
	RestoreResumed       = "resumed"
	RestoreInterrupted   = "interrupted"
	RestoreAccessLowered = "access_lowered"
	RestoreFailed        = "failed"
	CapRestore           = "restore.v1"
	CodeAgentResuming    = "agent_resuming"
)

type DiffLine struct {
	Number int    `json:"number,omitempty"`
	Kind   string `json:"kind"`
	Text   string `json:"text"`
}

type FileDiff struct {
	Lines       []DiffLine `json:"lines"`
	Additions   int        `json:"additions"`
	Deletions   int        `json:"deletions"`
	ContentOnly bool       `json:"contentOnly,omitempty"`
}

// ToolDetail is a union keyed by Kind; MarshalJSON writes only that kind's fields.
type ToolDetail struct {
	Kind        string
	Command     string
	Description string
	Path        string
	Diff        *FileDiff
	Query       string
	Name        string
	Input       json.RawMessage
	Model       string // a task's: the model its sub-agent runs on
	Tokens      int64  // a task's: the context its sub-agent last answered from
	Phase       string // a workflow agent's: the phase of its workflow it runs in
}

func (d ToolDetail) MarshalJSON() ([]byte, error) {
	switch d.Kind {
	case "shell":
		return json.Marshal(struct {
			Kind        string `json:"kind"`
			Command     string `json:"command"`
			Description string `json:"description,omitempty"`
		}{d.Kind, d.Command, d.Description})
	case "read":
		return json.Marshal(struct {
			Kind string `json:"kind"`
			Path string `json:"path"`
		}{d.Kind, d.Path})
	case "edit", "write":
		return json.Marshal(struct {
			Kind string    `json:"kind"`
			Path string    `json:"path"`
			Diff *FileDiff `json:"diff,omitempty"`
		}{d.Kind, d.Path, d.Diff})
	case "search":
		return json.Marshal(struct {
			Kind  string `json:"kind"`
			Query string `json:"query"`
			Path  string `json:"path,omitempty"`
		}{d.Kind, d.Query, d.Path})
	case "task":
		return json.Marshal(struct {
			Kind        string `json:"kind"`
			Description string `json:"description"`
			Model       string `json:"model,omitempty"`
			Tokens      int64  `json:"tokens,omitempty"`
			Phase       string `json:"phase,omitempty"`
		}{d.Kind, d.Description, d.Model, d.Tokens, d.Phase})
	case "other":
		input := d.Input
		if len(input) == 0 {
			input = json.RawMessage("null")
		}
		return json.Marshal(struct {
			Kind        string          `json:"kind"`
			Name        string          `json:"name"`
			Input       json.RawMessage `json:"input"`
			Description string          `json:"description,omitempty"`
		}{d.Kind, d.Name, input, d.Description})
	}
	return nil, errors.New("proto: unknown tool detail kind " + d.Kind)
}

// UnmarshalJSON reads back the null that MarshalJSON writes for an other call's missing input as none.
func (d *ToolDetail) UnmarshalJSON(b []byte) error {
	type plain ToolDetail
	if err := json.Unmarshal(b, (*plain)(d)); err != nil {
		return err
	}
	if string(d.Input) == "null" {
		d.Input = nil
	}
	return nil
}

type ToolCall struct {
	ToolUseID  string     `json:"toolUseId"`
	Name       string     `json:"name"`
	Detail     ToolDetail `json:"detail"`
	Status     string     `json:"status"`
	Output     *string    `json:"output,omitempty"`
	DurationMs *int64     `json:"durationMs,omitempty"`
}

type TaskItem struct {
	// ID is Claude's id for a task of its TaskCreate, so a restored timeline can apply later TaskUpdates.
	ID     string `json:"id,omitempty"`
	Text   string `json:"text"`
	Status string `json:"status"`
}

type TurnUsage struct {
	InputTokens     int `json:"inputTokens"`
	OutputTokens    int `json:"outputTokens"`
	CacheReadTokens int `json:"cacheReadTokens,omitempty"`
}

// HarnessSwitch marks the notice that opens a bot's Home chat after its owner moved it to another harness. From and
// To are provider ids.
type HarnessSwitch struct {
	From string `json:"from"`
	To   string `json:"to"`
}

// Item is a TimelineItem, a union keyed by Kind; MarshalJSON writes only
// that kind's fields next to id, seq and ts.
type Item struct {
	ContextChange *ContextChange
	ID            string
	Seq           int64
	Ts            int64
	Kind          string
	Text          string
	Call          *ToolCall
	Tasks         []TaskItem
	Trigger       string
	OK            bool
	DurationMs    int64
	Error         string
	Usage         *TurnUsage
	Delivery      *Delivery
	HostLink      *HostLink
	// Switch is a notice's: the harness switch it tells of.
	Switch *HarnessSwitch
	// Created marks the notice that stands for a new bot's kickoff turn, BotKickoff.
	Created bool

	ConnectorRequest *ConnectorRequest
	File             *SentFile
	// ParentToolUseID is the tool call that spawned the sub-agent this item belongs to.
	ParentToolUseID string
	// Origin is who wrote a user item pocketd sent itself: wake, question, context or handoff. Empty for the user's own.
	Origin string
	// From is the name of the bot that handed the work over, on a user item of origin handoff.
	From string
	// ReplyTo is what the owner's item in a bot's chat replies to.
	ReplyTo *ReplyTo
	// Files are what the owner sent a bot with a user item, read with bot.attachment.
	Files []ItemFile
	// Stopped says who stopped the turn this result ends.
	Stopped *Stopped
	// Via is the bot another bot's chat sent this item from.
	Via *Via

	Ask     *Ask
	Handoff *Handoff
}

// The kinds of ItemFile.
const (
	FileImage = "image"
	FileOther = "file"
)

// ItemFile is a file of the owner's message to a bot. Width and Height are an image's, 0 when its format doesn't tell.
type ItemFile struct {
	FileID string `json:"fileId"`
	Name   string `json:"name"`
	Kind   string `json:"kind"`
	Width  int    `json:"width,omitempty"`
	Height int    `json:"height,omitempty"`
}

// StoppedByOwner is Stopped.By for the owner; any other is a bot's id.
const StoppedByOwner = "owner"

type Stopped struct {
	By string `json:"by"`
}

// ReplyTo is the item a message replies to: item ItemID of session AgentID, quoted as Snippet.
type ReplyTo struct {
	AgentID string `json:"agentId"`
	ItemID  string `json:"itemId"`
	Snippet string `json:"snippet"`
}

func (it Item) MarshalJSON() ([]byte, error) {
	type head struct {
		Kind            string     `json:"kind"`
		ID              string     `json:"id"`
		Seq             int64      `json:"seq"`
		Ts              int64      `json:"ts"`
		ParentToolUseID string     `json:"parentToolUseId,omitempty"`
		Origin          string     `json:"origin,omitempty"`
		From            string     `json:"from,omitempty"`
		ReplyTo         *ReplyTo   `json:"replyTo,omitempty"`
		Files           []ItemFile `json:"files,omitempty"`
		Stopped         *Stopped   `json:"stopped,omitempty"`
		Via             *Via       `json:"via,omitempty"`
	}
	h := head{it.Kind, it.ID, it.Seq, it.Ts, it.ParentToolUseID, it.Origin, it.From, it.ReplyTo, it.Files, it.Stopped, it.Via}
	switch it.Kind {
	case "user", "assistant", "thinking", "plan", "report":
		return json.Marshal(struct {
			head
			Text    string         `json:"text"`
			Handoff *ContextChange `json:"handoff,omitempty"`
		}{h, it.Text, it.ContextChange})
	case "tool":
		return json.Marshal(struct {
			head
			Call *ToolCall `json:"call"`
		}{h, it.Call})
	case "tasks":
		items := it.Tasks
		if items == nil {
			items = []TaskItem{}
		}
		return json.Marshal(struct {
			head
			Items []TaskItem `json:"items"`
		}{h, items})
	case "compact":
		return json.Marshal(struct {
			head
			Trigger string `json:"trigger"`
		}{h, it.Trigger})
	case "result":
		return json.Marshal(struct {
			head
			OK         bool       `json:"ok"`
			DurationMs int64      `json:"durationMs"`
			Error      string     `json:"error,omitempty"`
			Usage      *TurnUsage `json:"usage,omitempty"`
		}{h, it.OK, it.DurationMs, it.Error, it.Usage})
	case "notice":
		return json.Marshal(struct {
			head
			Text    string         `json:"text,omitempty"`
			Error   string         `json:"error,omitempty"`
			Switch  *HarnessSwitch `json:"switch,omitempty"`
			Created bool           `json:"created,omitempty"`
		}{h, it.Text, it.Error, it.Switch, it.Created})
	case "delivery":
		d := it.Delivery
		if d == nil {
			d = &Delivery{}
		}
		return json.Marshal(struct {
			head
			*Delivery
		}{h, d})
	case "host_link":
		l := it.HostLink
		if l == nil {
			l = &HostLink{}
		}
		return json.Marshal(struct {
			head
			*HostLink
		}{h, l})
	case "connector_request":
		r := it.ConnectorRequest
		if r == nil {
			r = &ConnectorRequest{}
		}
		return json.Marshal(struct {
			head
			*ConnectorRequest
		}{h, r})
	case "file":
		sent := it.File
		if sent == nil {
			sent = &SentFile{}
		}
		return json.Marshal(struct {
			head
			*SentFile
		}{h, sent})
	case "ask":
		ask := it.Ask
		if ask == nil {
			ask = &Ask{}
		}
		return json.Marshal(struct {
			head
			*Ask
		}{h, ask})
	case "handoff":
		handoff := it.Handoff
		if handoff == nil {
			handoff = &Handoff{}
		}
		return json.Marshal(struct {
			head
			*Handoff
		}{h, handoff})
	}
	return nil, errors.New("proto: unknown item kind " + it.Kind)
}

func (it *Item) UnmarshalJSON(b []byte) error {
	var w struct {
		Handoff *ContextChange `json:"handoff"`

		Kind            string     `json:"kind"`
		ID              string     `json:"id"`
		Seq             int64      `json:"seq"`
		Ts              int64      `json:"ts"`
		ParentToolUseID string     `json:"parentToolUseId"`
		Origin          string     `json:"origin"`
		From            string     `json:"from"`
		ReplyTo         *ReplyTo   `json:"replyTo"`
		Files           []ItemFile `json:"files"`
		Stopped         *Stopped   `json:"stopped"`
		Via             *Via       `json:"via"`
		Text            string     `json:"text"`
		Call            *ToolCall  `json:"call"`
		Items           []TaskItem `json:"items"`
		Trigger         string     `json:"trigger"`
		OK              bool       `json:"ok"`
		DurationMs      int64      `json:"durationMs"`
		Error           string     `json:"error"`
		Usage           *TurnUsage `json:"usage"`

		Switch  *HarnessSwitch `json:"switch"`
		Created bool           `json:"created"`
	}
	if err := json.Unmarshal(b, &w); err != nil {
		return err
	}
	*it = Item{ContextChange: w.Handoff, ID: w.ID, Seq: w.Seq, Ts: w.Ts, Kind: w.Kind, Text: w.Text, Call: w.Call, Tasks: w.Items, Trigger: w.Trigger,
		OK: w.OK, DurationMs: w.DurationMs, Error: w.Error, Usage: w.Usage, ParentToolUseID: w.ParentToolUseID, Origin: w.Origin, From: w.From, ReplyTo: w.ReplyTo, Files: w.Files, Stopped: w.Stopped, Via: w.Via, Switch: w.Switch, Created: w.Created}
	switch w.Kind {
	case "delivery":
		it.Delivery = &Delivery{}
		return json.Unmarshal(b, it.Delivery)
	case "host_link":
		it.HostLink = &HostLink{}
		return json.Unmarshal(b, it.HostLink)
	case "connector_request":
		it.ConnectorRequest = &ConnectorRequest{}
		return json.Unmarshal(b, it.ConnectorRequest)
	case "file":
		it.File = &SentFile{}
		return json.Unmarshal(b, it.File)
	case "ask":
		it.Ask = &Ask{}
		return json.Unmarshal(b, it.Ask)
	case "handoff":
		it.Handoff = &Handoff{}
		return json.Unmarshal(b, it.Handoff)
	}
	return nil
}

type AgentSummary struct {
	ID         string `json:"id"`
	TerminalID string `json:"terminalId"`
	Title      string `json:"title"`
	// Provisional is a title still taken from the first prompt, which naming or the provider will replace.
	Provisional bool   `json:"provisional,omitempty"`
	Cwd         string `json:"cwd"`
	Provider    string `json:"provider"`
	Model       string `json:"model,omitempty"`
	Effort      string `json:"effort,omitempty"`
	Access      string `json:"access,omitempty"`
	Status      string `json:"status"`
	Failed      bool   `json:"failed,omitempty"`
	// Error is the first line of the failed turn's error; only with Failed.
	Error      string `json:"error,omitempty"`
	Attached   bool   `json:"attached"`
	Restore    string `json:"restore,omitempty"`
	Compacting bool   `json:"compacting,omitempty"`
	Pinned     bool   `json:"pinned,omitempty"`
	RemoteURL  string `json:"remoteUrl,omitempty"`
	Epoch      int64  `json:"epoch"`
	MaxSeq     int64  `json:"maxSeq"`
	Resets     int64  `json:"resets,omitempty"` // timeline clears; when it moves, held items are stale
	// Cut is the last reset a rewind's cut, which drops only the items from the rewound prompt on; never sent.
	Cut               bool   `json:"-"`
	ProviderSessionID string `json:"providerSessionId,omitempty"`
	CreatedAt         int64  `json:"createdAt"`
	UpdatedAt         int64  `json:"updatedAt"`
	Project           string `json:"project,omitempty"`
	Worktree          string `json:"worktree,omitempty"`
	MainWorktree      bool   `json:"mainWorktree,omitempty"`
	ProjectID         string `json:"projectId,omitempty"`
	Tree              string `json:"tree,omitempty"`
	Branch            string `json:"branch,omitempty"`
	TokensUsed        int64  `json:"tokensUsed,omitempty"`
	ContextWindow     int64  `json:"contextWindow,omitempty"`
	Origin            string `json:"origin"`
	Activity          string `json:"activity,omitempty"`
	// Account is the managed account the agent runs on; empty is the built-in login.
	Account string `json:"account,omitempty"`
	// Switching is the account the agent moves to once its turn ends, "builtin"
	// for the built-in login; empty when it stays.
	Switching string `json:"switching,omitempty"`
	// ChatOnly is an agent Pocket runs without its TUI: only the chat drives it.
	ChatOnly bool `json:"chatOnly,omitempty"`
	// Goal is what the agent keeps working toward across turns, set by /goal.
	Goal Goal `json:"goal,omitzero"`
	// Options are the model settings the agent runs on, by the agent's id for each.
	Options map[string]string `json:"options,omitempty"`
	// Parent is the session this one was delegated or forked from, as Relationship says.
	Parent       string `json:"parent,omitempty"`
	Relationship string `json:"relationship,omitempty"` // subagent or fork
	// CreatedBy is user, agent, automation or board; empty is user.
	CreatedBy  string         `json:"createdBy,omitempty"`
	Delegation *DelegationRef `json:"delegation,omitempty"`
	Recap      Recap          `json:"recap,omitzero"`
	// Bot is the bot the session runs as; nil for one that is no bot.
	Bot *Bot `json:"bot,omitempty"`
}

// Bot is a session's bot: its role (template member key), the name a client shows for it, and its bot id, which
// Bot Home maps sessions with.
type Bot struct {
	Role string `json:"role"`
	Name string `json:"name"`
	ID   string `json:"botId,omitempty"`
}

// BotOf is b as clients are told it; nil for nil.
func BotOf(b *bots.Bot) *Bot {
	if b == nil {
		return nil
	}
	return &Bot{Role: b.Role, Name: b.Name, ID: b.ID}
}

// GoalFailed is Claude's judge giving a goal up; Codex has no such status.
const GoalFailed = "failed"

// GoalComplete is a goal met.
const GoalComplete = "complete"

// Goal is an agent's /goal. Status is Codex's (active, paused, blocked,
// usageLimited, budgetLimited, complete) or GoalFailed.
type Goal struct {
	Objective   string `json:"objective"`
	Status      string `json:"status"`
	TokensUsed  int64  `json:"tokensUsed,omitempty"`
	TokenBudget int64  `json:"tokenBudget,omitempty"`
}

type PermissionRequest struct {
	Machine   *MachineRequest    `json:"machine,omitempty"`
	RequestID string             `json:"requestId"`
	AgentID   string             `json:"agentId"`
	ToolName  string             `json:"toolName"`
	Detail    ToolDetail         `json:"detail"`
	Options   []PermissionOption `json:"options,omitempty"`
	// Feedback is set when a deny can carry a message back to the agent.
	Feedback bool `json:"feedback,omitempty"`
	// FromAgentID is set when a member's request shows on its chain root: AgentID is the root's session, this the
	// member that asked; FromBot is that member's bot name.
	FromAgentID string `json:"fromAgentId,omitempty"`
	FromBot     string `json:"fromBot,omitempty"`
	// OwnerOnly is a question no bot may answer for its owner.
	OwnerOnly bool `json:"-"`
}

// OptionBotAlways allows a bot's command from now on: it becomes one the bot runs without asking.
const OptionBotAlways = "bot-always"

// PermissionOption is an allow variant offered beside plain allow and deny.
type PermissionOption struct {
	ID    string `json:"id"`
	Label string `json:"label"`
}
