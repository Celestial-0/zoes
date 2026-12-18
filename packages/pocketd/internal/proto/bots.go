package proto

import (
	"crypto/sha256"
	"encoding/hex"
	"regexp"
	"slices"
	"strings"

	"pocketd/internal/botstore"
)

// CapBotsV2 gates bot.list and group.list, the generic bots' read side.
const CapBotsV2 = "bots.v2"

// BotKickoff is the hidden first turn pocketd sends a new bot's Home chat. Its timeline shows it as a notice
// {kind: notice, text: "Bot created", created: true}, never as the owner's message.
const BotKickoff = "Zoes: you were just created. Start your first-run setup."

// briefSays ends the first line of a brief, after the name of the bot that wrote it.
const briefSays = " made you and says:"

// BotBrief is what bot maker tells a bot it made to do on its first turn, as its kickoff carries it.
func BotBrief(maker, message string) string {
	return maker + briefSays + "\n" + message
}

// KickoffPrompt is a bot's kickoff turn: BotKickoff, then the brief of the bot that made it, when one did.
func KickoffPrompt(brief string) string {
	if strings.TrimSpace(brief) == "" {
		return BotKickoff
	}
	return BotKickoff + "\n\n" + brief
}

// IsBotKickoff says whether a user message is a kickoff turn: BotKickoff alone, or followed by a BotBrief.
func IsBotKickoff(text string) bool {
	text = strings.TrimSpace(text)
	if text == BotKickoff {
		return true
	}
	brief, ok := strings.CutPrefix(text, BotKickoff+"\n\n")
	head, _, ok2 := strings.Cut(brief, "\n")
	return ok && ok2 && strings.HasSuffix(head, briefSays)
}

// Where a bot's kickoff stands, BotInfo.Kickoff.
const (
	KickoffStarting    = botstore.KickoffStarting
	KickoffRunning     = botstore.KickoffRunning
	KickoffReplied     = botstore.KickoffReplied
	KickoffStartFailed = botstore.KickoffStartFailed
	KickoffNoReply     = botstore.KickoffNoReply
)

// The error codes a hand-off between bots is refused with.
const (
	CodeNotAMember   = botstore.CodeNotAMember
	CodeChainTooDeep = botstore.CodeChainTooDeep
	CodeChainLoop    = botstore.CodeChainLoop
)

// BotInfo is a bot as clients see it. Project is the project's path, "" for a bot of no project; Access is its mode
// (ask, edits, auto, full); TerminalID its home chat.
type BotInfo struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Project  string `json:"project,omitempty"`
	Template string `json:"template,omitempty"`
	Model    string `json:"model,omitempty"`
	Effort   string `json:"effort,omitempty"`
	// Agent is the harness it runs on, a provider id; Workers the harnesses its workers may run on. Both are
	// absent from a pocketd before harnesses, whose bots run on claude.
	Agent          string   `json:"agent,omitempty"`
	Workers        []string `json:"workers,omitempty"`
	Access         string   `json:"access"`
	GitHubIdentity string   `json:"githubIdentity,omitempty"`
	Paused         bool     `json:"paused,omitempty"`
	TerminalID     string   `json:"terminalId,omitempty"`
	// Avatar is its mascot, "mascot:<accessory>:<colour>" (the desktop's ui::mascot Look), or from an older client an
	// emoji; "" for the default mascot. FirstRun is true until the turn answering
	// the owner's first message ends. Kickoff is where its first turn, BotKickoff, stands (a Kickoff* value, ""
	// for a bot made before kickoffs or on a linked host); KickoffError says why a start_failed or no_reply one failed.
	Avatar       string `json:"avatar,omitempty"`
	FirstRun     bool   `json:"firstRun,omitempty"`
	Kickoff      string `json:"kickoff,omitempty"`
	KickoffError string `json:"kickoffError,omitempty"`
	CreatedAt    int64  `json:"createdAt"`
	// Connectors are the bot's MCP servers by name, in order; never their config or secrets.
	Connectors []string `json:"connectors,omitempty"`
	// CodeWork is where a ticket the bot files lands: never, todo or queued. OpenAtOnce caps its open tickets.
	CodeWork   string `json:"codeWork,omitempty"`
	OpenAtOnce int    `json:"openAtOnce,omitempty"`
	// TicketQuiet are the changes to a ticket it filed that don't wake it, of TicketWakeKinds.
	TicketQuiet []string `json:"ticketQuiet,omitempty"`
	// TicketOnlyFound keeps a ticket wake that found nothing out of the Home chat.
	TicketOnlyFound bool `json:"ticketOnlyFound,omitempty"`
	// Tickets lets it file tickets (file_ticket); off, its code work goes to its workers.
	Tickets bool `json:"tickets,omitempty"`
	// BotWakes are the bots whose hand-offs it takes.
	BotWakes []BotWake `json:"botWakes,omitempty"`
	// Unread says the bot said something its owner hasn't read; the new messages divider goes above item UnreadItemID
	// of Home chat UnreadAgentID.
	Unread        bool   `json:"unread,omitempty"`
	UnreadAgentID string `json:"unreadAgentId,omitempty"`
	UnreadItemID  string `json:"unreadItemId,omitempty"`
	// Host is the linked host it runs on, "" for this computer. HomeAgentID is its Home chat there, a tagged session
	// id (host/agent), while one is open; HostError ("Couldn't reach <host>") says its host can't be reached, and its
	// work waits until it can or the owner moves it here.
	Host        string `json:"host,omitempty"`
	HomeAgentID string `json:"homeAgentId,omitempty"`
	HostError   string `json:"hostError,omitempty"`
	// Projects are the projects it works in, by path, in order; Project is the first, kept for older clients.
	Projects []string `json:"projects,omitempty"`
	// Pinned puts it in the strip at the top; PinnedAt is when, unix ms, and orders the strip oldest first.
	Pinned   bool  `json:"pinned,omitempty"`
	PinnedAt int64 `json:"pinnedAt,omitempty"`
	// Job is what it is for: SOUL.md's first paragraph. Its instructions are the rest of SOUL.md, read and written
	// through bot.file.
	Job string `json:"job,omitempty"`
	// NewWork is how its new work starts: now (right away) or ask (asks before starting).
	NewWork string `json:"newWork,omitempty"`
	// Reviews lets pocketd read its work for failures worth a next step: its activity's suggestions.
	Reviews bool `json:"reviews,omitempty"`
	// Folders are the folders it keeps to, globs relative to the project such as "apps/web/**"; none is anywhere.
	// An edit outside them is flagged before merge, never blocked.
	Folders []string `json:"folders,omitempty"`
	// Allow are the commands it runs without asking: the command text, with an optional trailing *.
	Allow []string `json:"allow,omitempty"`
	// Running counts its turns and workers under way. Needs is the line saying what it waits on its owner for, "" when
	// nothing.
	Running int    `json:"running,omitempty"`
	Needs   string `json:"needs,omitempty"`
}

// NewWorks are how a bot's new work may start: right away, or after asking its owner (the default).
var NewWorks = []string{botstore.NewWorkNow, botstore.NewWorkAsk}

// BotWake is a bot's rule for taking hand-offs: the bot From hands it work About, and wants an answer within
// AnswerWithinHours. A rule that is off is kept, and told to no one.
type BotWake struct {
	From              string `json:"from"`
	About             string `json:"about"`
	AnswerWithinHours int    `json:"answerWithinHours"`
	Enabled           bool   `json:"enabled"`
}

// CodeWorks are where a ticket a bot files may land: never filed, To do, or Queued.
var CodeWorks = []string{"never", "todo", "queued"}

// TicketWakeKinds are the changes to a ticket a bot filed that can wake it.
var TicketWakeKinds = botstore.TicketWakeKinds

// MaxOpenAtOnce bounds the open tickets a bot may have filed.
const MaxOpenAtOnce = 12

// GroupInfo is a group of bots as clients see it. Members are bot ids in order; GitHubIdentity is "" when it inherits.
type GroupInfo struct {
	ID             string   `json:"id"`
	Name           string   `json:"name"`
	Project        string   `json:"project,omitempty"`
	Template       string   `json:"template,omitempty"`
	GitHubIdentity string   `json:"githubIdentity"`
	Members        []string `json:"members"`
	CreatedAt      int64    `json:"createdAt"`
}

// BotList is every bot in order, sent whole on hello and on each change to a connection with bots.v2.
type BotList struct {
	Type string    `json:"type"`
	Bots []BotInfo `json:"bots"`
}

func NewBotList(bs []BotInfo) BotList {
	if bs == nil {
		bs = []BotInfo{}
	}
	return BotList{"bot.list", bs}
}

// GroupList is every group in order, sent whole on hello and on each change to a connection with bots.v2.
type GroupList struct {
	Type   string      `json:"type"`
	Groups []GroupInfo `json:"groups"`
}

// NewGroupList sends no null: a nil list and a group's nil members both go out as [].
func NewGroupList(gs []GroupInfo) GroupList {
	out := make([]GroupInfo, len(gs))
	for i, g := range gs {
		if g.Members == nil {
			g.Members = []string{}
		}
		out[i] = g
	}
	return GroupList{"group.list", out}
}

// The bots.v2 Phase 1 error codes a client acts on.
const (
	// CodeBotExists refuses bot.create, bot.update or draft.accept: the name is taken on this host (case-insensitive).
	CodeBotExists    = "bot_exists"
	CodeUnknownBot   = "unknown_bot"
	CodeUnknownGroup = "unknown_group"
	// CodeStaleFile refuses bot.file.write: the file changed since its baseRevision. Detail is its revision now.
	CodeStaleFile = "stale_file"
	// CodeDraftGone refuses draft.accept or draft.dismiss: the draft was accepted, dismissed, expired or never made.
	CodeDraftGone = "draft_gone"
	// CodeOwnLoginNotAcknowledged refuses githubIdentity "owner" sent without ackOwnLogin (decision 23).
	CodeOwnLoginNotAcknowledged = "own_login_not_acknowledged"
)

// A bot's or group's GitHub identity: the bots' App, or the owner's own login (decision 22). A bot may also send ""
// to inherit its group's.
const (
	IdentityApp   = "app"
	IdentityOwner = "owner"
)

var GitHubIdentities = []string{IdentityApp, IdentityOwner}

// A draft's kind, and where it stands. An open draft expires 14 days after it was made (decision 19).
const (
	DraftBot   = "bot"
	DraftSkill = "skill"
	// DraftMemory is a lesson a bot suggests from its owner's correction.
	DraftMemory = "memory"

	DraftOpen      = "open"
	DraftAccepted  = "accepted"
	DraftDismissed = "dismissed"
	DraftExpired   = "expired"
)

// TemplateUser is where every template comes from: saved by the user under state/templates/.
const TemplateUser = "user"

// MaxBotFileBytes bounds bot.file.write's content: a soul or a skill, never a dump.
const MaxBotFileBytes = 256 << 10

var skillName = regexp.MustCompile(`^[a-z0-9][a-z0-9-]{0,63}$`)

// ValidSkillName is a skill's folder name under a bot's skills/: kebab case, 64 characters at most.
func ValidSkillName(name string) bool { return skillName.MatchString(name) }

// FileRevision is a bot file's revision: the sha256 of its bytes in hex. A file that does not exist has revision "".
func FileRevision(data []byte) string {
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:])
}

// BotPatch is bot.update's change; a nil field stays as it is. Project "" moves the bot to no project, Model "" to
// the host default, GitHubIdentity "" to its group's. Agent switches its harness: its Home chat ends and the next
// starts there, and a model or effort the patch doesn't name goes back to the default. Workers replaces the list of
// harnesses its workers may run on; an empty list is its own harness only. AllTools puts Tools back to every tool; it never comes with
// Tools. An empty Tools list is no built-in tool at all.
type BotPatch struct {
	Name            *string   `json:"name,omitempty"`
	Project         *string   `json:"project,omitempty"`
	Model           *string   `json:"model,omitempty"`
	Effort          *string   `json:"effort,omitempty"`
	Agent           *string   `json:"agent,omitempty"`
	Workers         *[]string `json:"workers,omitempty"`
	Access          *string   `json:"access,omitempty"`
	GitHubIdentity  *string   `json:"githubIdentity,omitempty"`
	Avatar          *string   `json:"avatar,omitempty"`
	Paused          *bool     `json:"paused,omitempty"`
	Askers          *[]string `json:"askers,omitempty"`
	Tools           *[]string `json:"tools,omitempty"`
	AllTools        bool      `json:"allTools,omitempty"`
	DisallowedTools *[]string `json:"disallowedTools,omitempty"`
	CodeWork        *string   `json:"codeWork,omitempty"`
	OpenAtOnce      *int      `json:"openAtOnce,omitempty"`
	TicketQuiet     *[]string `json:"ticketQuiet,omitempty"`
	TicketOnlyFound *bool     `json:"ticketOnlyFound,omitempty"`
	Tickets         *bool     `json:"tickets,omitempty"`
	// BotWakes replaces the whole list.
	BotWakes *[]BotWake `json:"botWakes,omitempty"`
	// Host moves it to a linked host by id, or back to this computer with "": its next Home chat starts there.
	Host *string `json:"host,omitempty"`
	// Projects replaces the projects it works in, by path; Project is its first. Pinned pins it to the top or unpins it.
	Projects *[]string `json:"projects,omitempty"`
	Pinned   *bool     `json:"pinned,omitempty"`
	// Job rewrites only SOUL.md's first paragraph; "" puts back the placeholder that asks the owner.
	Job     *string `json:"job,omitempty"`
	NewWork *string `json:"newWork,omitempty"`
	Reviews *bool   `json:"reviews,omitempty"`
	// Folders and Allow replace their lists; Remove in settings sends Allow without that rule.
	Folders *[]string `json:"folders,omitempty"`
	Allow   *[]string `json:"allow,omitempty"`
}

// GroupPatch is group.update's change; a nil field stays as it is. Members replaces the list in order; a bot in
// another group moves out of it. A group's
// identity is always app or owner.
type GroupPatch struct {
	Name           *string   `json:"name,omitempty"`
	Members        *[]string `json:"members,omitempty"`
	GitHubIdentity *string   `json:"githubIdentity,omitempty"`
}

// SkillDraft is a skill a bot proposed: its folder name under skills/ and its SKILL.md.
type SkillDraft struct {
	Name string `json:"name"`
	Body string `json:"body"`
}

// BotDraft is a bot a bot proposed. Connectors are server names only: a draft never holds a secret.
type BotDraft struct {
	Name       string       `json:"name"`
	Soul       string       `json:"soul"`
	Skills     []SkillDraft `json:"skills"`
	Connectors []string     `json:"connectors"`
}

// MemoryDraft is a lesson a bot suggests: Text as the fact would read, for Project ("" every Project), from the
// owner's words Quote. Replaces is the fact it would change and Previous that fact's text.
type MemoryDraft struct {
	Text     string `json:"text"`
	Project  string `json:"project,omitempty"`
	Replaces string `json:"replaces,omitempty"`
	Previous string `json:"previous,omitempty"`
	Quote    string `json:"quote"`
}

// DraftBody is a draft's content: exactly one of Bot, Skill and Memory, as its kind says. draft.accept's edits take
// the same shape and replace it whole.
type DraftBody struct {
	Bot    *BotDraft    `json:"bot,omitempty"`
	Skill  *SkillDraft  `json:"skill,omitempty"`
	Memory *MemoryDraft `json:"memory,omitempty"`
}

// Kind is the kind of the one field set; "" when none or more than one is.
func (d DraftBody) Kind() string {
	kind, n := "", 0
	if d.Bot != nil {
		kind, n = DraftBot, n+1
	}
	if d.Skill != nil {
		kind, n = DraftSkill, n+1
	}
	if d.Memory != nil {
		kind, n = DraftMemory, n+1
	}
	if n != 1 {
		return ""
	}
	return kind
}

// Valid is a draft pocketd may store or accept: one kind; names not blank; skill names valid and distinct in a bot.
func (d DraftBody) Valid() bool {
	switch d.Kind() {
	case DraftBot:
		return d.Bot.valid()
	case DraftSkill:
		return d.Skill.valid()
	case DraftMemory:
		return strings.TrimSpace(d.Memory.Text) != ""
	}
	return false
}

func (s SkillDraft) valid() bool { return ValidSkillName(s.Name) && strings.TrimSpace(s.Body) != "" }

func (b BotDraft) valid() bool {
	names := map[string]bool{}
	for _, s := range b.Skills {
		if !s.valid() || names[s.Name] {
			return false
		}
		names[s.Name] = true
	}
	return strings.TrimSpace(b.Name) != "" && !slices.Contains(b.Connectors, "")
}

// sendable is d with every nil list as [], copied so the caller's draft is not changed.
func (d DraftBody) sendable() DraftBody {
	d.Bot = sendableBot(d.Bot)
	return d
}

func sendableBot(b *BotDraft) *BotDraft {
	if b == nil {
		return nil
	}
	c := *b
	if c.Skills == nil {
		c.Skills = []SkillDraft{}
	}
	if c.Connectors == nil {
		c.Connectors = []string{}
	}
	return &c
}

// DraftResult is what draft.accept made: the new bot's id (for a skill, the bot that got it).
type DraftResult struct {
	BotIDs []string `json:"botIds"`
}

// DraftInfo is a draft as the owner's clients see it, body included (a bot only ever gets a draft's id and status).
// ProposerBotID is the bot whose run proposed it, and for a skill the bot that gets it. Result is nil until accept.
type DraftInfo struct {
	ID            string `json:"id"`
	Kind          string `json:"kind"`
	ProposerBotID string `json:"proposerBotId"`
	Status        string `json:"status"`
	Why           string `json:"why,omitempty"`
	DraftBody
	Result    *DraftResult `json:"result,omitempty"`
	CreatedAt int64        `json:"createdAt"`
	ExpiresAt int64        `json:"expiresAt"`
}

// DraftList is every draft the owner can still see, newest first, sent whole on hello and on each change to a
// connection with bots.v2.
type DraftList struct {
	Type   string      `json:"type"`
	Drafts []DraftInfo `json:"drafts"`
}

func NewDraftList(ds []DraftInfo) DraftList {
	out := make([]DraftInfo, len(ds))
	for i, d := range ds {
		d.DraftBody = d.DraftBody.sendable()
		if d.Result != nil && d.Result.BotIDs == nil {
			d.Result = &DraftResult{BotIDs: []string{}}
		}
		out[i] = d
	}
	return DraftList{"draft.list", out}
}

// SkillInfo is one skill in a bot's skills/: Sha is its SKILL.md's sha256 now. Approved is false for a skill never
// approved, or changed since it was ("changed, approve again", decision 20); launch links only approved ones.
type SkillInfo struct {
	Name     string `json:"name"`
	Sha      string `json:"sha"`
	Approved bool   `json:"approved"`
}

// BotSkills is one bot's skills, pushed on hello and again when they or their approvals change.
type BotSkills struct {
	Type   string      `json:"type"`
	BotID  string      `json:"botId"`
	Skills []SkillInfo `json:"skills"`
}

func NewBotSkills(botID string, ss []SkillInfo) BotSkills {
	if ss == nil {
		ss = []SkillInfo{}
	}
	return BotSkills{"bot.skills", botID, ss}
}

// BotFile answers bot.file.read, and a bot.file.write that landed: the file's content and its revision now
// (FileRevision; "" for a file that does not exist yet).
type BotFile struct {
	Type     string `json:"type"`
	ID       string `json:"id,omitempty"`
	BotID    string `json:"botId"`
	Path     string `json:"path"`
	Content  string `json:"content"`
	Revision string `json:"revision"`
}

func NewBotFile(id, botID, path, content, revision string) BotFile {
	return BotFile{"bot.file", id, botID, path, content, revision}
}

// TemplateMemberInfo is one member a template creates: its key in the template, the bot's name and model, and the
// names of the skills it comes with.
type TemplateMemberInfo struct {
	Key    string   `json:"key"`
	Name   string   `json:"name"`
	Model  string   `json:"model,omitempty"`
	Skills []string `json:"skills"`
}

// TemplateInfo is a template as the gallery shows it. Description is the gallery's "What it does first". Connectors are the MCP servers its members come with, by name (offered, never
// attached); Automations is how many automations it defines.
type TemplateInfo struct {
	ID             string               `json:"id"`
	Name           string               `json:"name"`
	Source         string               `json:"source"`
	Description    string               `json:"description,omitempty"`
	GitHubIdentity string               `json:"githubIdentity"`
	Members        []TemplateMemberInfo `json:"members"`
	Connectors     []string             `json:"connectors"`
	Automations    int                  `json:"automations"`
}

// TemplateList is every template, built-ins first. ID is template.list's request id; "" on a push after a change.
type TemplateList struct {
	Type      string         `json:"type"`
	ID        string         `json:"id,omitempty"`
	Templates []TemplateInfo `json:"templates"`
}

func NewTemplateList(id string, ts []TemplateInfo) TemplateList {
	out := make([]TemplateInfo, len(ts))
	for i, t := range ts {
		members := make([]TemplateMemberInfo, len(t.Members))
		for j, m := range t.Members {
			if m.Skills == nil {
				m.Skills = []string{}
			}
			members[j] = m
		}
		t.Members = members
		if t.Connectors == nil {
			t.Connectors = []string{}
		}
		out[i] = t
	}
	return TemplateList{"template.list", id, out}
}

// The bot.memory error codes: bot.memory.set names a fact that is gone, bot.memory.undo a change that is gone or isn't
// the latest change to its fact.
const (
	CodeUnknownFact        = "unknown_fact"
	CodeUnknownMemoryEntry = "unknown_memory_entry"
	CodeNotUndoable        = "not_undoable"
)

// FactStates are the states bot.memory.set may move a fact to; a fact the bot saves starts "new".
var FactStates = []string{"kept", "archived"}

// MemorySource is where a fact came from (chat, run, ticket, bot for another bot, owner) and how to name it.
type MemorySource struct {
	Kind  string `json:"kind"`
	Label string `json:"label"`
}

// MemoryFact is one line of a bot's MEMORY.md, or an archived one it no longer reads. State is new, kept or archived.
type MemoryFact struct {
	ID        string       `json:"id"`
	Text      string       `json:"text"`
	State     string       `json:"state"`
	Source    MemorySource `json:"source"`
	CreatedAt int64        `json:"createdAt"`
	ChangedAt int64        `json:"changedAt"`
	// Project is the project id the fact holds in; absent for every Project the bot works in.
	Project string `json:"project,omitempty"`
}

// Recalled is a fact a worker's preamble quoted: its id, text, Project and where it came from.
type Recalled struct {
	ID      string       `json:"id"`
	Text    string       `json:"text"`
	Project string       `json:"project,omitempty"`
	Source  MemorySource `json:"source"`
}

// MemoryMerge is lines of a memory a tidy-up made one: the texts it took in and the text it made.
type MemoryMerge struct {
	From []string `json:"from"`
	Into string   `json:"into"`
}

// MemoryEntry is one change to a fact: added, kept, archived, edited or forgotten, by the bot or the owner. Text is
// the fact after it (before it, for a forget). Undoable is whether it is the latest change to its fact.
// The nightly tidy-up is one entry, change tidied by actor tidy, with no factId: text says what it did ("Tidied 12
// lines: 3 merged, 9 moved to archive"), merged and archived which lines, and undoable is whether each of them is
// still the latest change to its fact. Undo takes all of it back.
type MemoryEntry struct {
	ID       string        `json:"id"`
	FactID   string        `json:"factId"`
	Change   string        `json:"change"`
	Actor    string        `json:"actor"`
	Text     string        `json:"text"`
	At       int64         `json:"at"`
	Undoable bool          `json:"undoable"`
	Merged   []MemoryMerge `json:"merged,omitempty"`
	Archived []string      `json:"archived,omitempty"`
}

// BotMemory is a bot's facts, newest first, and its latest changes, newest first. It answers bot.memory (ID is its
// request id) and is sent again, with no ID, after each change to that bot's memory.
type BotMemory struct {
	Type    string        `json:"type"`
	ID      string        `json:"id,omitempty"`
	BotID   string        `json:"botId"`
	Facts   []MemoryFact  `json:"facts"`
	History []MemoryEntry `json:"history"`
}

func NewBotMemory(id, botID string, facts []MemoryFact, history []MemoryEntry) BotMemory {
	if facts == nil {
		facts = []MemoryFact{}
	}
	if history == nil {
		history = []MemoryEntry{}
	}
	return BotMemory{"bot.memory", id, botID, facts, history}
}

// The kinds of a bot's activity entry, and for each the states its State takes: a ticket's is the Board's state
// (todo, queued, live, closed) with Status and ClosedWhy beside it; a run's is working, done, quiet, failed or held; a
// hand-off's sent (waiting), answered or noanswer; a memory change's the change itself (added, kept, archived, edited,
// forgotten, tidied).
const (
	ActivityTicket  = "ticket"
	ActivityRun     = "run"
	ActivityHandoff = "handoff"
	ActivityMemory  = "memory"
	ActivityWorker  = "worker" // State is its task's status, as Delegation.Status
)

// The bucket of a work item: a run, a hand-off or a worker.
const (
	BucketNow  = "now"
	BucketNext = "next"
	BucketDone = "done"
)

// The states of a run and of a hand-off.
const (
	RunWorking = "working"
	RunDone    = "done"
	RunQuiet   = "quiet"
	RunFailed  = "failed"
	RunHeld    = "held" // its bot is paused

	HandoffSent     = "sent"
	HandoffAnswered = "answered"
	HandoffNoAnswer = "noanswer"
)

// What woke a run: its schedule, a webhook hit, the owner's Run now (a webhook wake's runs started by hand read as
// webhook, as pocketd can't tell them apart), or a ticket the bot filed.
const (
	TriggerSchedule = "schedule"
	TriggerWebhook  = "webhook"
	TriggerManual   = "manual"
	TriggerTicket   = "ticket"
)

// MaxActivity is how many entries a bot's activity holds, newest first.
const MaxActivity = 200

// ActivityEntry is one line of a bot's activity. ID is "<kind>:<source id>", stable across reads; At is when it last
// changed, unix ms. Title is the line as pocketd words it; the fields past Detail are the kind's own.
type ActivityEntry struct {
	ID     string `json:"id"`
	Kind   string `json:"kind"`
	At     int64  `json:"at"`
	Title  string `json:"title"`
	State  string `json:"state"`
	Detail string `json:"detail,omitempty"`

	// A ticket: its Board id, number, status while live and why it closed, as the Board has them.
	TicketID  string `json:"ticketId,omitempty"`
	Number    int64  `json:"number,omitempty"`
	Status    string `json:"status,omitempty"`
	ClosedWhy string `json:"closedWhy,omitempty"`

	// A run: what woke it, the wake to run again, the session it ran in and when it ended (0 while it works).
	Trigger      string `json:"trigger,omitempty"`
	AutomationID string `json:"automationId,omitempty"`
	AgentID      string `json:"agentId,omitempty"`
	EndedAt      int64  `json:"endedAt,omitempty"`

	// A memory change that can be undone: the history entry bot.memory.undo takes.
	Undo string `json:"undo,omitempty"`

	// A work item: now, next or done. A worker's session is AgentID.
	Bucket string `json:"bucket,omitempty"`
	PR     PRRef  `json:"pr,omitzero"`

	// A worker: the facts of its bot its preamble quoted.
	Recalled []Recalled `json:"recalled,omitempty"`
}

// Suggestion is a next step a review of a bot's work found: a failure nobody has taken up. ID names its evidence
// ("worker:<task>", "run:<run>", "ticket:<ticket>/<session>"), so new evidence is a new suggestion; bot.suggestion.dismiss
// takes it. At is when it failed, unix ms. Why says what failed; AgentID is the session it failed in, TaskID the
// worker whose log shows it, TicketID its ticket.
type Suggestion struct {
	ID       string `json:"id"`
	At       int64  `json:"at"`
	Title    string `json:"title"`
	Why      string `json:"why,omitempty"`
	AgentID  string `json:"agentId,omitempty"`
	TaskID   string `json:"taskId,omitempty"`
	TicketID string `json:"ticketId,omitempty"`
}

// BotActivity is a bot's entries, newest first, and its suggestions, newest first. It answers bot.activity (ID is its
// request id) and is sent again, with no ID, after each change to what it holds.
type BotActivity struct {
	Type        string          `json:"type"`
	ID          string          `json:"id,omitempty"`
	BotID       string          `json:"botId"`
	Entries     []ActivityEntry `json:"entries"`
	Suggestions []Suggestion    `json:"suggestions,omitempty"`
}

func NewBotActivity(id, botID string, entries []ActivityEntry, suggestions []Suggestion) BotActivity {
	if entries == nil {
		entries = []ActivityEntry{}
	}
	return BotActivity{"bot.activity", id, botID, entries, suggestions}
}

// ItemMarks is the owner's marks on one item of a bot's chat: its reactions, in the order they were added, and
// whether it is pinned.
type ItemMarks struct {
	AgentID   string   `json:"agentId"`
	ItemID    string   `json:"itemId"`
	Reactions []string `json:"reactions"`
	Pinned    bool     `json:"pinned"`
}

// BotMarks is every mark on a bot's chat. It is sent on bot.open and again after each change.
type BotMarks struct {
	Type  string      `json:"type"`
	BotID string      `json:"botId"`
	Marks []ItemMarks `json:"marks"`
}

// NewBotMarks folds ms, oldest first, into one entry per item, in the order each item was first marked.
func NewBotMarks(botID string, ms []botstore.Mark) BotMarks {
	out := []ItemMarks{}
	at := map[[2]string]int{}
	for _, m := range ms {
		key := [2]string{m.AgentID, m.ItemID}
		i, ok := at[key]
		if !ok {
			i, at[key] = len(out), len(out)
			out = append(out, ItemMarks{AgentID: m.AgentID, ItemID: m.ItemID, Reactions: []string{}})
		}
		switch m.Kind {
		case botstore.MarkReact:
			out[i].Reactions = append(out[i].Reactions, m.Value)
		case botstore.MarkPin:
			out[i].Pinned = true
		}
	}
	return BotMarks{"bot.marks", botID, out}
}
