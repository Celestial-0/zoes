package proto

import (
	"encoding/json"
	"slices"
	"strings"
	"time"
	"unicode/utf8"

	"pocketd/internal/providers"
)

const CapAutomations = "automations.v1"

const (
	CodeInvalidAutomation = "invalid_automation"
	CodeUnknownAutomation = "unknown_automation"
	CodeUnknownProject    = "unknown_project"
	CodeAutomationBusy    = "automation_busy"
)

// Where a bot's wake sends its results.
const (
	ResultsNew  = "new"
	ResultsHome = "home"
)

const (
	MinEveryMin = 5
	MaxEveryMin = 10080
	MaxName     = 80
)

type Schedule struct {
	Kind     string `json:"kind"`               // "days" | "interval" | "webhook"
	Days     []int  `json:"days,omitempty"`     // days only: 0=Sun..6=Sat, non-empty, unique
	Time     string `json:"time,omitempty"`     // days only: "HH:MM" 24h, daemon local time
	EveryMin int    `json:"everyMin,omitempty"` // interval only: 5..10080
}

// Valid: a days schedule has days and a time but no everyMin; an interval has only everyMin.
func (s Schedule) Valid() bool {
	switch s.Kind {
	case "days":
		if len(s.Days) == 0 || s.EveryMin != 0 {
			return false
		}
		for i, d := range s.Days {
			if d < 0 || d > 6 || slices.Contains(s.Days[:i], d) {
				return false
			}
		}
		_, _, ok := ParseClock(s.Time)
		return ok
	case "interval":
		return len(s.Days) == 0 && s.Time == "" && s.EveryMin >= MinEveryMin && s.EveryMin <= MaxEveryMin
	}
	return false
}

// ValidFor is Valid, or a webhook-only schedule when the automation runs on a webhook.
func (s Schedule) ValidFor(webhook bool) bool {
	if s.Kind == "webhook" {
		return webhook && len(s.Days) == 0 && s.Time == "" && s.EveryMin == 0
	}
	return s.Valid()
}

// ParseClock reads a 24h "HH:MM".
func ParseClock(s string) (hour, minute int, ok bool) {
	if len(s) != 5 || s[2] != ':' {
		return 0, 0, false
	}
	for _, i := range []int{0, 1, 3, 4} {
		if s[i] < '0' || s[i] > '9' {
			return 0, 0, false
		}
	}
	hour, minute = int(s[0]-'0')*10+int(s[1]-'0'), int(s[3]-'0')*10+int(s[4]-'0')
	return hour, minute, hour < 24 && minute < 60
}

type Automation struct {
	ID       string   `json:"id"`
	Name     string   `json:"name"`
	Prompt   string   `json:"prompt"`
	Provider string   `json:"provider"`
	Folder   string   `json:"folder"`
	Schedule Schedule `json:"schedule"`
	// ResultsTo is where a bot's run reports: ResultsHome, its Home chat, or a new chat each time (ResultsNew, or empty).
	ResultsTo string `json:"resultsTo,omitempty"`
	// OnlyWhenFound keeps a run that found nothing out of the chat: it ends quiet.
	OnlyWhenFound bool `json:"onlyWhenFound,omitempty"`
	// TimeZone is the IANA zone a days schedule's clock time is in; empty is the host's.
	TimeZone  string `json:"timeZone,omitempty"`
	Enabled   bool   `json:"enabled"`
	NextRunAt int64  `json:"nextRunAt,omitempty"` // unix ms; omitted when disabled
	// Access is what a run may do without asking, one of Accesses; empty is the agent's own settings.
	Access string `json:"access,omitempty"`
	// NewWorktree starts each run in a fresh Worktree of Folder, named from the prompt.
	NewWorktree bool `json:"newWorktree,omitempty"`
	// Base is the branch a NewWorktree run starts from; empty is the project's default.
	Base string `json:"base,omitempty"`
	// Model and Effort start each run, as a session's; empty leaves them to the agent.
	Model  string `json:"model,omitempty"`
	Effort string `json:"effort,omitempty"`
	// CreatedBy is the session whose agent made it; empty is the user.
	CreatedBy string `json:"createdBy,omitempty"`
	// Bound is the session a run posts into; one that closed gets a new session.
	Bound string `json:"bound,omitempty"`
	// BotID is the bot each run starts as; empty runs as no bot.
	BotID string `json:"botId,omitempty"`
	// CreatedByBot is the bot that made it through schedule_task; only that bot may change or delete it.
	CreatedByBot string `json:"createdByBot,omitempty"`
	// EnabledBy is the person who last turned it on (botstore.Owner today): the approver of a bot's runs.
	EnabledBy string `json:"enabledBy,omitempty"`
	// EnabledAt is when EnabledBy turned it on, unix ms.
	EnabledAt int64 `json:"enabledAt,omitempty"`
	// Webhook runs it on a POST to /hooks/<id>/<WebhookToken> on the loopback MCP port, signed with
	// WebhookSecret (HMAC-SHA256 of the body, hex, in X-Anywhere-Signature) when one is set.
	// A webhook-only automation has the schedule {"kind": "webhook"} and no next run.
	Webhook bool `json:"webhook,omitempty"`
	// WebhookURL is where Webhook listens; the server fills it in for clients, and it isn't stored.
	WebhookURL string `json:"webhookUrl,omitempty"`
	// Never sent to clients.
	WebhookSecret string `json:"-"`
	// WebhookToken is the capability in the URL, minted by pocketd. The id isn't one: sessions list it and
	// read each other's transcripts. Never sent to clients; only WebhookURL carries it, to the owner.
	WebhookToken string `json:"-"`
}

// Valid is what a client's automation.save must satisfy.
func (a Automation) Valid() bool {
	name := utf8.RuneCountInString(strings.TrimSpace(a.Name))
	return name >= 1 && name <= MaxName && a.Prompt != "" && len(a.Prompt) <= MaxPrompt &&
		providers.Get(a.Provider) != nil && a.Folder != "" && a.Schedule.ValidFor(a.Webhook) && a.validZone() && (a.ResultsTo == "" || a.ResultsTo == ResultsNew || a.ResultsTo == ResultsHome) &&
		(a.Access == "" || slices.Contains(Accesses, a.Access)) && !strings.HasPrefix(a.Base, "-")
}

// validZone is whether TimeZone is empty, or names a zone for a days schedule.
func (a Automation) validZone() bool {
	if a.TimeZone == "" {
		return true
	}
	_, err := time.LoadLocation(a.TimeZone)
	return a.Schedule.Kind == "days" && a.TimeZone != "Local" && err == nil
}

// Location is the zone a's clock times are in: its TimeZone, or nil for the clock of whoever asks.
func (a Automation) Location() *time.Location {
	if loc, err := time.LoadLocation(a.TimeZone); err == nil && a.TimeZone != "" {
		return loc
	}
	return nil
}

type Run struct {
	ID           string `json:"id"`
	AutomationID string `json:"automationId"`
	Status       string `json:"status"`  // pending running waiting succeeded failed skipped cancelled held
	Trigger      string `json:"trigger"` // "schedule" | "manual"
	Why          string `json:"why,omitempty"`
	Summary      string `json:"summary,omitempty"`
	StartedAt    int64  `json:"startedAt"` // unix ms; for skipped, the due time
	FinishedAt   int64  `json:"finishedAt,omitempty"`
	AgentID      string `json:"agentId,omitempty"`
	TerminalID   string `json:"terminalId,omitempty"`
	// Access is the permission mode the run started on; Worktree the new
	// Worktree it ran in, empty when it ran in the folder as it was.
	Access   string `json:"access,omitempty"`
	Worktree string `json:"worktree,omitempty"`
	// Quiet is a run that ended having found nothing; Summary says why.
	Quiet bool `json:"quiet,omitempty"`
	// TurnAfter is the bound session's timeline seq before the run's prompt went into it, zero for a run in a new
	// session. Never sent to clients.
	TurnAfter int64 `json:"-"`
	// TurnPrompt is the run's prompt, and TurnEntry its queue entry when it queued behind the session's other
	// messages, kept like TurnAfter.
	TurnPrompt string `json:"-"`
	TurnEntry  string `json:"-"`
}

// Automations is the full snapshot, runs newest first. It is never a delta.
type Automations struct {
	Type        string       `json:"type"`
	Automations []Automation `json:"automations"`
	Runs        []Run        `json:"runs"`
}

func NewAutomations(autos []Automation, runs []Run) Automations {
	if autos == nil {
		autos = []Automation{}
	}
	if runs == nil {
		runs = []Run{}
	}
	return Automations{"automations", autos, runs}
}

func decodeAutomation(raw json.RawMessage, dst **Automation) bool {
	f, ok := strictObject(raw, "id", "name", "prompt", "provider", "folder", "schedule", "enabled", "access", "newWorktree", "base", "model", "effort", "botId", "timeZone", "resultsTo", "onlyWhenFound")
	if !ok {
		return false
	}
	for _, k := range []string{"name", "prompt", "provider", "folder", "schedule", "enabled"} {
		if _, has := f[k]; !has {
			return false
		}
	}
	if _, ok := strictObject(f["schedule"], "kind", "days", "time", "everyMin"); !ok {
		return false
	}
	var a Automation
	if json.Unmarshal(raw, &a) != nil {
		return false
	}
	// The form doesn't say whether an automation runs on a webhook; the server keeps what the stored one has and checks again.
	check := a
	check.Webhook = a.Schedule.Kind == "webhook"
	if !check.Valid() {
		return false
	}
	*dst = &a
	return true
}
