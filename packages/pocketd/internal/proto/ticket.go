package proto

import (
	"encoding/json"
	"net/url"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"pocketd/internal/providers"
)

// CapBoard: board.* verbs and the board snapshot.
const CapBoard = "board.v1"

const CapBoardRun = "board-run.v1"
const CapBoardComments = "board-comments.v1"
const CapBoardCommentFiles = "board-comment-files.v1"
const CapBoardCommentStorage = "board-comment-files.v2"

// CapBoardPick: board.pick, a status chosen by hand, and the activity events in board.comments.
const CapBoardPick = "board-pick.v1"

// CapBoardLabels: board.label makes a label, and the board snapshot lists them with their colors.
const CapBoardLabels = "board-labels.v1"

// PickColumns are the statuses board.pick takes, as the desktop names its columns.
var PickColumns = []string{"needsYou", "inReview", "working", "queued", TicketTodo, "done", "merged"}

const (
	EventRenamed   = "renamed"
	EventDescribed = "described"
	EventMoved     = "moved"
)

type TicketEvent struct {
	ID        int64  `json:"id"`
	Actor     string `json:"actor"`
	Kind      string `json:"kind"`
	Value     string `json:"value,omitempty"`
	CreatedAt int64  `json:"createdAt"`
}

const (
	MaxTicketComment    = 8000
	MaxCommentFiles     = 8
	MaxCommentFileBytes = 8 << 20
)

type TicketComment struct {
	ID        int64               `json:"id"`
	Author    string              `json:"author"`
	Body      string              `json:"body"`
	CreatedAt int64               `json:"createdAt"`
	Files     []TicketCommentFile `json:"files,omitempty"`
}

type TicketCommentFile struct {
	ID         int64  `json:"id"`
	Name       string `json:"name"`
	Size       int64  `json:"size"`
	StorageKey string `json:"storageKey,omitempty"`
}

type CommentFileUpload struct {
	Name   string `json:"name"`
	Data   []byte `json:"data"`
	Stored bool   `json:"stored,omitempty"`
}

type CommentFileDownload struct {
	Type     string `json:"type"`
	ID       string `json:"id"`
	Name     string `json:"name"`
	FileData []byte `json:"fileData"`
}

type TicketComments struct {
	Type     string          `json:"type"`
	TicketID string          `json:"ticketId"`
	Comments []TicketComment `json:"comments"`
	Events   []TicketEvent   `json:"ticketEvents"`
}

const (
	CodeInvalidTicket = "invalid_ticket"
	CodeUnknownTicket = "unknown_ticket"
	CodeTicketBusy    = "ticket_busy"
)

const (
	MinBoardLimit     = 1
	MaxBoardLimit     = 12
	DefaultBoardLimit = 4
	MaxTicketTitle    = 200
	MaxTicketPriority = 4
)

const (
	TicketTodo   = "todo"
	TicketQueued = "queued"
	TicketLive   = "live"
	TicketClosed = "closed"
)

const (
	TicketStarting = "starting"
	TicketWorking  = "working"
	TicketNeedsYou = "needsYou"
	TicketDone     = "done"
	TicketFailed   = "failed"
	TicketStopped  = "stopped"
	TicketIdle     = "idle"
)

const (
	ClosedByUser  = "closed"
	ClosedMerged  = "merged"
	ClosedDeleted = "deleted"
)

// Ticket is a piece of work on the Board. State says where it is in its life;
// Status, while it is live, what its session is doing.
type Ticket struct {
	ID       string `json:"id"`
	Title    string `json:"title"`
	Prompt   string `json:"prompt"`
	Provider string `json:"provider"`
	Folder   string `json:"folder"`
	// Base is the branch its Worktree starts from; empty is the project's default.
	Base  string `json:"base,omitempty"`
	State string `json:"state"`
	// Order places a todo or queued ticket in its column; queued ones start lowest first.
	Order      int64  `json:"order"`
	Status     string `json:"status,omitempty"`
	Why        string `json:"why,omitempty"`
	AgentID    string `json:"agentId,omitempty"`
	TerminalID string `json:"terminalId,omitempty"`
	Worktree   string `json:"worktree,omitempty"`
	CreatedAt  int64  `json:"createdAt"`
	ChangedAt  int64  `json:"changedAt"`
	ClosedAt   int64  `json:"closedAt,omitempty"`
	ClosedWhy  string `json:"closedWhy,omitempty"`
	CloseFrom  string `json:"-"`
	// Relaunch: Start again was asked, so the next pump launches it whatever the limit.
	Relaunch bool `json:"relaunch,omitempty"`
	// Number is its short ID on the Board, unique among the tickets.
	Number int64 `json:"number,omitempty"`
	// Priority is 1 (urgent) to 4 (low); 0 is none. It never moves a ticket in line.
	Priority int        `json:"priority,omitempty"`
	Labels   []string   `json:"labels,omitempty"`
	Run      *TicketRun `json:"-"`
	// Picked is the column the owner put it in by hand, shown in place of the one its state gives; any start or close drops it.
	Picked string `json:"picked,omitempty"`
	// FiledBy is the bot that filed it, "" for the owner. FiledByName is the bot's name when it filed, kept after the
	// bot is deleted; FiledRunAt is when the run that filed it started, unix ms, 0 when it was no run.
	FiledBy     string `json:"filedBy,omitempty"`
	FiledByName string `json:"filedByName,omitempty"`
	FiledRunAt  int64  `json:"filedRunAt,omitempty"`
}

// TicketRun is the launch reviewed for a ticket, independent of its editable description.
type TicketRun struct {
	Model   string            `json:"model,omitempty"`
	Effort  string            `json:"effort,omitempty"`
	Access  string            `json:"access,omitempty"`
	Plan    bool              `json:"plan,omitempty"`
	Options map[string]string `json:"options,omitempty"`
	Name    string            `json:"name,omitempty"`
	PR      string            `json:"pr,omitempty"`
	Local   bool              `json:"local,omitempty"`
	Message string            `json:"message,omitempty"`
}

func (r *TicketRun) valid() bool {
	return r == nil || ((r.Access == "" || slices.Contains(Accesses, r.Access)) &&
		(!r.Local || r.PR == "" && r.Name == "") && len(r.Name) <= 255 && len(r.Message) <= MaxPrompt && (r.PR == "" || validPullRequest(r.PR)))
}

func validPullRequest(value string) bool {
	number := strings.TrimPrefix(value, "#")
	if strings.HasPrefix(value, "https://") {
		u, err := url.Parse(value)
		if err != nil || u.Host == "" || u.User != nil {
			return false
		}
		before, suffix, ok := strings.Cut(u.Path, "/pull/")
		if !ok || !strings.Contains(strings.TrimPrefix(before, "/"), "/") {
			return false
		}
		number = suffix
	}
	n, err := strconv.ParseUint(number, 10, 64)
	return err == nil && n > 0
}

func (t Ticket) RunPrompt() string {
	parts := []string{t.Prompt}
	first, _, _ := strings.Cut(t.Prompt, "\n")
	if strings.TrimSpace(first) != t.Title && (t.Run != nil || len(t.Title)+len(t.Prompt)+2 <= MaxPrompt) {
		parts = []string{t.Title, t.Prompt}
	}
	if t.Run != nil {
		if message := strings.TrimSpace(t.Run.Message); message != "" {
			parts = append(parts, message)
		}
	}
	return strings.Join(parts, "\n\n")
}

// Valid is what a client's board.save must satisfy.
func (t Ticket) Valid() bool {
	title := utf8.RuneCountInString(strings.TrimSpace(t.Title))
	return title >= 1 && title <= MaxTicketTitle && strings.TrimSpace(t.Prompt) != "" && len(t.Prompt) <= MaxPrompt &&
		providers.Get(t.Provider) != nil && t.Folder != "" && !strings.HasPrefix(t.Base, "-") &&
		t.Priority >= 0 && t.Priority <= MaxTicketPriority && validLabels(t.Labels) && t.Run.valid() && len(t.RunPrompt()) <= MaxPrompt
}

// MaxLabel and MaxTicketLabels bound the labels the owner makes and a ticket carries.
const (
	MaxLabel        = 40
	MaxTicketLabels = 20
)

type BoardLabel struct {
	Name  string `json:"name"`
	Color string `json:"color"`
}

func validLabels(labels []string) bool {
	if len(labels) > MaxTicketLabels {
		return false
	}
	for i, l := range labels {
		if n := utf8.RuneCountInString(l); n < 1 || n > MaxLabel || strings.TrimSpace(l) != l || slices.Contains(labels[:i], l) {
			return false
		}
	}
	return true
}

// HoldsSlot is whether t counts against the Board's limit.
func (t Ticket) HoldsSlot() bool {
	return t.State == TicketLive && slices.Contains([]string{TicketStarting, TicketWorking, TicketNeedsYou}, t.Status)
}

// Board is the full snapshot; it is never a delta.
type Board struct {
	Type    string       `json:"type"`
	Tickets []Ticket     `json:"tickets"`
	Limit   int          `json:"limit"`
	Labels  []BoardLabel `json:"boardLabels,omitempty"`
}

func NewBoard(tickets []Ticket, limit int, labels []BoardLabel) Board {
	if tickets == nil {
		tickets = []Ticket{}
	}
	return Board{"board", tickets, limit, labels}
}

func decodeTicket(raw json.RawMessage, dst **Ticket) bool {
	f, ok := strictObject(raw, "id", "title", "prompt", "provider", "folder", "base", "priority", "labels", "run")
	if !ok {
		return false
	}
	for _, k := range []string{"title", "prompt", "provider", "folder"} {
		if _, has := f[k]; !has {
			return false
		}
	}
	var t Ticket
	if json.Unmarshal(raw, &t) != nil {
		return false
	}
	if run, has := f["run"]; has {
		if _, ok := strictObject(run, "model", "effort", "access", "plan", "options", "name", "pr", "local", "message"); !ok {
			return false
		}
		t.Run = &TicketRun{}
		if json.Unmarshal(run, t.Run) != nil {
			return false
		}
	}
	if !t.Valid() {
		return false
	}
	*dst = &t
	return true
}
