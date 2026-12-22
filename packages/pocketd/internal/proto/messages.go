package proto

import (
	"encoding/json"
	"errors"
	"math"
	"slices"
	"strings"

	"pocketd/internal/botstore"
)

type ClientMessage struct {
	BrowserResult   json.RawMessage
	DirectLink      *DirectLinkConfig
	MachinePolicy   *MachinePolicy
	MachineTasks    *MachineTasks
	TaskResult      *TaskResult
	Type            string
	ID              string
	Token           string
	OwnerToken      string
	ClientID        string
	ProtocolVersion float64
	AgentID         string
	Text            string
	Handoff         *ChatHandoff
	SinceSeq        *float64
	Limit           *float64
	RequestID       string
	Decision        string
	Option          string
	Message         string
	Answers         map[string]string
	AgentIDs        []string
	Pinned          bool
	Spec            *LaunchSpec
	Key             string
	// Size is boat.create's machine size; empty is Boat's default.
	Size              string
	Value             string
	Caps              []string
	Protocol          *Range
	Code              string
	Name              string
	Platform          string
	Path              string
	Title             string
	Automation        *Automation
	AutomationID      string
	Ticket            *Ticket
	TicketID          string
	TaskID            string
	GoalID            string
	CommentFiles      []CommentFileUpload
	CommentFileID     int64
	Column            string
	Before            string
	ExpectedChangedAt *int64
	BoardLimit        int
	StartNow          bool
	Fresh             bool
	Enabled           bool
	LocalID           string
	Project           string
	Model             string
	Effort            string
	Access            string
	Options           map[string]string
	Action            string
	Server            string
	Repo              *RepoConfig
	Tracked           bool
	Settings          *SharedSettings
	// BeforeSeq pages agent.timeline backwards; never set with SinceSeq.
	BeforeSeq *float64
	// Front is agent.view's word on whether the app is in front; nil leaves it to the ids.
	Front *bool

	// The phone verbs' fields, in protocol.md. Count fields are 0 when absent.
	TerminalID       string
	Data             []byte // decoded from base64
	Cols, Rows       int
	Cwd              string
	Base, Branch     string
	Number           int // a PR's
	Setup            *bool
	DeleteBranch     bool
	Force            bool     // worktree.delete: delete a branch whose commits are nowhere else
	Subagents        []string // worktree.delete: whose terminals alone may be in it
	Tree             string
	Trees            []string
	Provider         string
	Account          string
	Cursor           int
	At               *DiffAt
	Context          *int
	IgnoreWhitespace bool
	MaxLines         int
	All              bool
	// ItemSeq is a checkpoint verb's user item: the prompt a rewind goes back to before.
	ItemSeq int64
	// Files is checkpoint.rewind's: put the files back too.
	Files        bool
	Skip         int
	Sha          string
	Against      string // git.compare's ref
	Paths        []string
	Staged       bool
	Amend        bool
	Lease        bool
	Body         string
	Draft        bool
	Method       string
	Revision     string
	Thread       string
	Resolved     bool
	Dir          string
	Query        string
	Max          int
	UploadID     string
	Index        int
	Last         bool
	Env          string
	Alert, Start *PushHandle
	Handle       *PushHandle
	Prefs        *PushPrefs
	Frequent     bool
	ActivityID   string
	Ended        bool
	// EntryID names a queue entry; Queue on agent.prompt queues it behind the turn.
	EntryID string
	Queue   bool

	// The host verbs' fields; host.add's optional name is Name.
	HostID     string
	HostTarget *HostTarget
	Password   string
	Update     bool
	Uninstall  bool
	ArchiveDir string

	// The bots.v2 verbs' fields (generic bots, Phase 1). They also read Name, HostID, Project (a path), Path and
	// Sha. Content is bot.file.write's file text.
	// Edits is nil when draft.accept takes the draft as it stands.
	BotID, GroupID, DraftID, TemplateID string
	// SuggestionID is the suggestion bot.suggestion.dismiss hides.
	SuggestionID                          string
	Template, Job, Avatar, GitHubIdentity string
	Members, Omit                         []string
	// BotAgent is the harness bot.create makes its bot on, Workers those its workers may run on.
	BotAgent string
	Workers  []string
	// Projects are the projects bot.create's bot works in, by path, in order; Project is ignored when set.
	Projects              []string
	AckOwnLogin           bool
	Content, BaseRevision string
	BotPatch              *BotPatch
	GroupPatch            *GroupPatch
	Edits                 *DraftBody
	// bot.connector.set's server entry (a JSON object, {{secret:KEY}} where a secret goes) and its secrets by KEY;
	// Name is the connector's name.
	Config  json.RawMessage
	Secrets map[string]string
	// bot.host.open's bot; From names the computer it comes from.
	Shipment *botstore.Shipment
	// bot.memory.set's fact and its one change: FactState, Text, FactProject ("" for every Project) or Forget.
	// bot.memory.undo names its change in EntryID. bot.memory.suggest's lesson is Text, from the owner's words Quote,
	// for Project (none: every Project).
	FactID, FactState    string
	FactProject          *string
	Quote                string
	PreviousNotes, Notes []string
	Forget               bool

	// cloud.login's optional api base URL.
	API string

	// cloud.route's route ("network" or "relay") and the machine whose relay slot moves, which uses HostID for the
	// machine routed; cloud.revoke's device.
	Route    string
	From     string
	DeviceID string

	// worktree.delete with worktrees.v1: move folders to the Trash, bound each teardown script, or skip it.
	Trash        bool
	TeardownSecs int
	Teardown     *bool
	// Seq is the last item of Home chat AgentID the owner read, on bot.read; Unread moves the mark back instead.
	Seq    int
	Unread bool
	FileID string
	// The bot.tasks.v1 verbs' fields: a page's TaskCursor and PageLimit (0 for the default), bot.tasks.list's
	// TaskGroup ("" for every group) and CountOnly, and bot.task.comment's CommentID; the comment's text is Text.
	TaskCursor, TaskGroup, CommentID string
	PageLimit                        int
	CountOnly, UnwatchTasks          bool
	// ItemID is an item of session AgentID in a bot's chat, on bot.react and bot.pin; Emoji is the reaction.
	ItemID string
	Emoji  string
	// ReplyTo and FileIDs are agent.prompt's to a bot's Home chat: what it replies to, and the files it sends.
	ReplyTo *ReplyTo
	FileIDs []string
	// Refs is what pocketd makes of ReplyTo and FileIDs; no client sends it. StoppedBy is agent.interrupt's from another
	// computer's pocketd: who stopped the turn, "" for the owner.
	Refs      []string
	StoppedBy string
	// Filter, Order and After are bot.library's: After is the id of the last entry of the page before.
	Filter string
	Order  string
	After  int64
	// Pid is the listener port.stop ends.
	Pid int

	// project.setup and project.unbundle: the remote to clone and set as origin, and the bundle on this machine to
	// unpack. Path and Branch are theirs too.
	Origin string
	Bundle string
	// StageDir is project.setup's and project.unbundle's optional folder of files to copy into the new checkout.
	StageDir string

	// session.move's options. MoveFiles is nil when absent and empty when none are to be copied.
	MoveFiles    []string
	MoveWorktree string
	MoveInto     string
	// MoveCopy sends a project the destination lacks from here instead of cloning it there.
	MoveCopy bool

	// The design.v1 verbs' fields; they also read AgentID, Name and DesignIDs. MoveFolderID is design.move's
	// folderId, nil for none; FolderID is the folder rename and delete name.
	DesignID, CallID, CreateID, FolderID, DesignCursor string
	DesignIDs                                          []string
	MoveFolderID                                       *string
	ExpectedContentRev, ExpectedCatalogVersion         int64
	Document                                           []byte
	// ReviewResult is design.reviewResult's answer; its request id is ID.
	ReviewResult *DesignReviewResult
}

// McpActions are what agent.mcp may do to a server before it lists them.
var McpActions = []string{"auth", "reconnect", "enable"}

var ErrMalformed = errors.New("Malformed message")

type fields map[string]json.RawMessage

func (f fields) has(key string) bool {
	_, ok := f[key]
	return ok
}

func (f fields) get(key string, dst any) bool {
	v, ok := f[key]
	return ok && string(v) != "null" && json.Unmarshal(v, dst) == nil
}

func (f fields) optional(key string, dst **float64) bool {
	if !f.has(key) {
		return true
	}
	*dst = new(float64)
	return f.get(key, *dst)
}

func (f fields) optionalString(key string, dst *string) bool {
	return !f.has(key) || f.get(key, dst)
}

func (f fields) stringList(key string, dst *[]string) bool {
	var items []*string
	if !f.get(key, &items) || slices.Contains(items, nil) {
		return false
	}
	*dst = make([]string, len(items))
	for n, item := range items {
		(*dst)[n] = *item
	}
	return true
}

func (f fields) optionalList(key string, dst *[]string) bool {
	return !f.has(key) || f.stringList(key, dst)
}

func (f fields) optionalAnswers(key string, dst *map[string]string) bool {
	return !f.has(key) || f.get(key, dst)
}

func (f fields) optionalRange(key string, dst **Range) bool {
	if !f.has(key) {
		return true
	}
	var r struct{ Min, Max *float64 }
	if !f.get(key, &r) || r.Min == nil || r.Max == nil || *r.Min != math.Trunc(*r.Min) || *r.Max != math.Trunc(*r.Max) {
		return false
	}
	*dst = &Range{int(*r.Min), int(*r.Max)}
	return true
}

// DecodeClient accepts what packages/protocol's ClientMessage accepts, except
// a limit below 1.
func DecodeClient(raw []byte) (ClientMessage, error) {
	var m ClientMessage
	var f fields
	if json.Unmarshal(raw, &f) != nil {
		return m, ErrMalformed
	}
	get, optional, optionalString, stringList, optionalList, optionalAnswers, optionalRange :=
		f.get, f.optional, f.optionalString, f.stringList, f.optionalList, f.optionalAnswers, f.optionalRange
	ok := get("type", &m.Type) && get("id", &m.ID)
	switch {
	case !ok:
	case m.Type == "hello":
		ok = optionalString("token", &m.Token) && optionalString("ownerToken", &m.OwnerToken) && get("clientId", &m.ClientID) && get("protocolVersion", &m.ProtocolVersion) &&
			optionalList("caps", &m.Caps) && optionalRange("protocol", &m.Protocol)
	case m.Type == "pair":
		ok = get("code", &m.Code) && get("name", &m.Name) && get("platform", &m.Platform) &&
			(m.Platform == "ios" || m.Platform == "android") && optionalRange("protocol", &m.Protocol)
	case m.Type == "agent.list", m.Type == "pair.begin", m.Type == "project.list":
	case m.Type == "agent.providers":
		ok = f.optionalBool("fresh", &m.Fresh)
	case m.Type == "browser.result":
		ok = m.ID != "" && get("result", &m.BrowserResult) && len(m.BrowserResult) <= 256<<10
	case m.Type == "agent.prompt":
		ok = get("agentId", &m.AgentID) && get("text", &m.Text) && f.optionalBool("queue", &m.Queue) && f.promptNote(&m)
	case m.Type == "agent.handoff.preview":
		ok = get("agentId", &m.AgentID) && get("provider", &m.Provider) && get("model", &m.Model)
	case m.Type == "agent.handoff":
		var h ChatHandoff
		ok = get("agentId", &m.AgentID) && get("text", &m.Text) && get("provider", &h.Provider) && get("model", &h.Model) && get("revision", &h.Revision) && h.Revision != "" && get("contextText", &h.Context) && len(h.Context) <= 64000
		m.Handoff = &h
	case m.Type == "agent.btw":
		ok = get("agentId", &m.AgentID) && get("text", &m.Text) && strings.TrimSpace(m.Text) != ""
	case m.Type == "agent.interrupt":
		ok = get("agentId", &m.AgentID) && optionalString("by", &m.StoppedBy)
	case m.Type == "agent.send_now", m.Type == "agent.compact", m.Type == "agent.close", m.Type == "agent.commands", m.Type == "agent.retitle", m.Type == "agent.suggest":
		ok = get("agentId", &m.AgentID)
	case m.Type == "agent.remote_control":
		ok = get("agentId", &m.AgentID) && get("enabled", &m.Enabled)
	case m.Type == "agent.mcp":
		ok = get("agentId", &m.AgentID) && optionalString("action", &m.Action) && optionalString("server", &m.Server) &&
			(m.Action == "" && m.Server == "" || slices.Contains(McpActions, m.Action) && m.Server != "")
	case m.Type == "skills.list":
		ok = get("provider", &m.Provider) && get("project", &m.Project) && m.Project != "" && optionalString("account", &m.Account)
	case m.Type == "agent.settings":
		ok = get("agentId", &m.AgentID) && optionalString("model", &m.Model) && optionalString("effort", &m.Effort) && optionalString("access", &m.Access) &&
			(!f.has("options") || get("options", &m.Options)) &&
			(m.Access == "" || m.Access != "settings" && slices.Contains(Accesses, m.Access)) && (m.Model != "" || m.Effort != "" || m.Access != "" || len(m.Options) > 0)
	case m.Type == "agent.pin":
		ok = get("agentId", &m.AgentID) && get("pinned", &m.Pinned)
	case m.Type == "agent.view":
		ok = stringList("agentIds", &m.AgentIDs) && f.optionalFlag("front", &m.Front)
	case m.Type == "agent.seen":
		ok = stringList("agentIds", &m.AgentIDs)
	case m.Type == "agent.timeline":
		ok = get("agentId", &m.AgentID) && optional("sinceSeq", &m.SinceSeq) && optional("beforeSeq", &m.BeforeSeq) && optional("limit", &m.Limit) &&
			(m.Limit == nil || *m.Limit >= 1 && *m.Limit <= 500) && (m.SinceSeq == nil || m.BeforeSeq == nil)
	case m.Type == "permission.resolve":
		ok = get("requestId", &m.RequestID) && get("decision", &m.Decision) && (m.Decision == "allow" || m.Decision == "deny") &&
			optionalString("option", &m.Option) && optionalString("message", &m.Message) && optionalAnswers("answers", &m.Answers)
	case m.Type == "agent.create":
		ok = get("requestId", &m.RequestID) && m.RequestID != "" && len(m.RequestID) <= 64 && decodeSpec(f["spec"], &m.Spec)
	case m.Type == "config.set":
		ok = get("key", &m.Key) && get("value", &m.Value) && validConfig(m.Key, m.Value)
	case m.Type == "agent.rename":
		ok = get("agentId", &m.AgentID) && get("title", &m.Title) && m.Title != ""
	case m.Type == "worktree.rename":
		ok = get("path", &m.Path) && m.Path != "" && get("title", &m.Title)
	case m.Type == "local.create":
		ok = get("localId", &m.LocalID) && ValidLocalID(m.LocalID) && get("project", &m.Project) && m.Project != "" && get("name", &m.Name)
	case m.Type == "local.rename":
		ok = get("localId", &m.LocalID) && ValidLocalID(m.LocalID) && get("title", &m.Title)
	case m.Type == "local.delete":
		ok = get("localId", &m.LocalID) && ValidLocalID(m.LocalID)
	case m.Type == "automation.save":
		ok = decodeAutomation(f["automation"], &m.Automation)
	case m.Type == "automation.enable":
		ok = get("automationId", &m.AutomationID) && get("enabled", &m.Enabled)
	case m.Type == "automation.delete", m.Type == "automation.run":
		ok = get("automationId", &m.AutomationID)
	case m.Type == "board.save":
		ok = decodeTicket(f["ticket"], &m.Ticket) && f.optionalBool("start", &m.StartNow) &&
			(!f.has("expectedChangedAt") || get("expectedChangedAt", &m.ExpectedChangedAt))
	case m.Type == "board.delete", m.Type == "board.start", m.Type == "board.close", m.Type == "board.reopen":
		ok = get("ticketId", &m.TicketID) && m.TicketID != ""
	case m.Type == "board.comments":
		ok = get("ticketId", &m.TicketID)
	case m.Type == "board.comment":
		ok = m.ID != "" && len(m.ID) <= 64 && get("ticketId", &m.TicketID) && m.TicketID != "" && get("body", &m.Body) && len(m.Body) <= MaxTicketComment &&
			(!f.has("files") || get("files", &m.CommentFiles))
	case m.Type == "board.comment.file":
		ok = m.ID != "" && get("ticketId", &m.TicketID) && m.TicketID != "" && get("fileId", &m.CommentFileID) && m.CommentFileID > 0
	case m.Type == "board.move":
		ok = get("ticketId", &m.TicketID) && m.TicketID != "" && get("column", &m.Column) && (m.Column == TicketTodo || m.Column == TicketQueued) &&
			optionalString("before", &m.Before) && (!f.has("expectedChangedAt") || get("expectedChangedAt", &m.ExpectedChangedAt))
	case m.Type == "board.label":
		ok = get("name", &m.Name) && m.Name != ""
	case m.Type == "board.pick":
		ok = get("ticketId", &m.TicketID) && m.TicketID != "" && get("column", &m.Column) && slices.Contains(PickColumns, m.Column)
	case m.Type == "board.limit":
		ok = f.integer("limit", &m.BoardLimit, MinBoardLimit, MaxBoardLimit)
	default:
		if decode := designVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := designAgentVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := hostLinksVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := shareWorkVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := machinePolicyVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := registryVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if handled, good := orchestratorVerb(f, &m); handled {
			ok = good
			break
		}
		if handled, good := checkpointVerb(f, &m); handled {
			ok = good
			break
		}
		if handled, good := hostVerb(f, &m); handled {
			ok = good
			break
		}
		if handled, good := botVerb(f, &m); handled {
			ok = good
			break
		}
		if handled, good := taskVerb(f, &m); handled {
			ok = good
			break
		}
		if handled, good := botHostVerb(f, &m); handled {
			ok = good
			break
		}
		if decode := cloudVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := boatVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := moveVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := setupVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := portVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		if decode := simVerbs[m.Type]; decode != nil {
			ok = decode(f, &m)
			break
		}
		decode := phoneVerb(m.Type)
		ok = decode != nil && decode(f, &m)
	}
	if !ok {
		return m, ErrMalformed
	}
	return m, nil
}

type HelloOK struct {
	Type            string     `json:"type"`
	ID              string     `json:"id"`
	ServerID        string     `json:"serverId"`
	Hostname        string     `json:"hostname"`
	ProtocolVersion int        `json:"protocolVersion"`
	Caps            []string   `json:"caps"`
	Protocol        Range      `json:"protocol"`
	Scopes          []string   `json:"scopes,omitempty"`
	Host            *HostState `json:"host,omitempty"`
	// Version is the pocketd build (the release tag, or a VCS stamp), not the protocol version.
	Version string `json:"version,omitempty"`
	// HostID is the machine's id in pocketd.db, the one the cloud lists it by, so a phone paired by QR code knows it.
	HostID string `json:"hostId,omitempty"`
	// LAN are the ip:port this machine serves over TLS on its local network, whose certificate's key is Pin (base64
	// SPKI DER), so a phone on the same network can skip Tailscale.
	LAN []string `json:"lan,omitempty"`
	Pin string   `json:"pin,omitempty"`
}

// NewHelloOK answers with the negotiated version and caps (see Negotiate) and this server's range.
func NewHelloOK(id, hostname string, version int, caps []string) HelloOK {
	return HelloOK{"hello.ok", id, hostname, hostname, version, caps, Range{MinVersion, MaxVersion}, nil, nil, "", "", nil, ""}
}

type PairOK struct {
	Type     string `json:"type"`
	ID       string `json:"id"`
	DeviceID string `json:"deviceId"`
	Token    string `json:"token"`
}

func NewPairOK(id, deviceID, token string) PairOK {
	return PairOK{"pair.ok", id, deviceID, token}
}

// PairOffer answers the owner's pair.begin with the code a phone redeems.
type PairOffer struct {
	Type      string `json:"type"`
	ID        string `json:"id"`
	URL       string `json:"url"`
	Code      string `json:"code"`
	ExpiresAt int64  `json:"expiresAt"`
}

func NewPairOffer(id, url, code string, expiresAt int64) PairOffer {
	return PairOffer{"pair.offer", id, url, code, expiresAt}
}

// PairDone tells the conn that began pairing which phone redeemed its code.
type PairDone struct {
	Type     string `json:"type"`
	DeviceID string `json:"deviceId"`
	Name     string `json:"name"`
}

func NewPairDone(deviceID, name string) PairDone { return PairDone{"pair.done", deviceID, name} }

type AgentList struct {
	Type   string         `json:"type"`
	ID     string         `json:"id,omitempty"`
	Agents []AgentSummary `json:"agents"`
}

func NewAgentList(id string, agents []AgentSummary) AgentList {
	if agents == nil {
		agents = []AgentSummary{}
	}
	return AgentList{"agent.list", id, agents}
}

// Command is a slash command an agent's chat takes.
type Command struct {
	Name         string `json:"name"`
	Description  string `json:"description,omitempty"`
	ArgumentHint string `json:"argumentHint,omitempty"`
}

type AgentCommands struct {
	Type     string    `json:"type"`
	ID       string    `json:"id"`
	AgentID  string    `json:"agentId"`
	Commands []Command `json:"commands"`
}

func NewAgentCommands(id, agentID string, commands []Command) AgentCommands {
	if commands == nil {
		commands = []Command{}
	}
	return AgentCommands{"agent.commands", id, agentID, commands}
}

// SkillsList is the slash commands provider offers in project on account, read off disk without running it.
type SkillsList struct {
	Type     string    `json:"type"`
	ID       string    `json:"id"`
	Provider string    `json:"provider"`
	Account  string    `json:"account,omitempty"`
	Project  string    `json:"project"`
	Commands []Command `json:"commands"`
}

func NewSkillsList(id, provider, account, project string, commands []Command) SkillsList {
	if commands == nil {
		commands = []Command{}
	}
	return SkillsList{"skills.list", id, provider, account, project, commands}
}

// AgentBtw answers a side question, which leaves the conversation as it was.
type AgentBtw struct {
	Type    string `json:"type"`
	ID      string `json:"id"`
	AgentID string `json:"agentId"`
	Answer  string `json:"answer"`
}

func NewAgentBtw(id, agentID, answer string) AgentBtw {
	return AgentBtw{"agent.btw", id, agentID, answer}
}

// CapSuggest gates agent.suggest.
const CapSuggest = "suggest.v1"

// AgentSuggestion answers agent.suggest: the message the user would likely send next, or "" for none.
type AgentSuggestion struct {
	Type    string `json:"type"`
	ID      string `json:"id"`
	AgentID string `json:"agentId"`
	Text    string `json:"text"`
}

func NewAgentSuggestion(id, agentID, text string) AgentSuggestion {
	return AgentSuggestion{"agent.suggestion", id, agentID, text}
}

// AgentRemoteControl answers agent.remote_control: the link the session continues at in
// the Claude app or claude.ai, or none once Remote Control is off.
type AgentRemoteControl struct {
	Type    string `json:"type"`
	ID      string `json:"id"`
	AgentID string `json:"agentId"`
	URL     string `json:"url,omitempty"`
}

func NewAgentRemoteControl(id, agentID, url string) AgentRemoteControl {
	return AgentRemoteControl{"agent.remote_control", id, agentID, url}
}

// McpServer is an MCP server the agent's session has, and how its connection stands:
// connected, pending, needsAuth, failed or disabled.
type McpServer struct {
	Name   string `json:"name"`
	Status string `json:"status"`
	Scope  string `json:"scope,omitempty"`
	Error  string `json:"error,omitempty"`
}

// AgentMcp lists the servers after any action the request asked for; a sign-in the user finishes in a browser
// carries its URL.
type AgentMcp struct {
	Type    string      `json:"type"`
	ID      string      `json:"id"`
	AgentID string      `json:"agentId"`
	Servers []McpServer `json:"servers"`
	AuthURL string      `json:"authUrl,omitempty"`
}

func NewAgentMcp(id, agentID string, servers []McpServer, authURL string) AgentMcp {
	if servers == nil {
		servers = []McpServer{}
	}
	return AgentMcp{"agent.mcp", id, agentID, servers, authURL}
}

type Worktree struct {
	Name   string `json:"name"`
	Path   string `json:"path"`
	Branch string `json:"branch"`
	IsMain bool   `json:"isMain"`
	// CreatedAt is when its folder was made, in Unix milliseconds; 0 when unknown.
	CreatedAt int64 `json:"createdAt,omitempty"`
}

type Project struct {
	ID        string     `json:"id,omitempty"`
	Path      string     `json:"path"`
	Name      string     `json:"name"`
	Worktrees []Worktree `json:"worktrees"`
}

type ProjectList struct {
	Type     string    `json:"type"`
	ID       string    `json:"id,omitempty"`
	Projects []Project `json:"projects"`
}

func NewProjectList(id string, projects []Project) ProjectList {
	if projects == nil {
		projects = []Project{}
	}
	return ProjectList{"project.list", id, projects}
}

type AgentUpdate struct {
	Type  string       `json:"type"`
	Agent AgentSummary `json:"agent"`
}

func NewAgentUpdate(a AgentSummary) AgentUpdate { return AgentUpdate{"agent.update", a} }

type AgentStream struct {
	Type    string `json:"type"`
	AgentID string `json:"agentId"`
	Epoch   int64  `json:"epoch"`
	Item    Item   `json:"item"`
}

func NewAgentStream(agentID string, epoch int64, item Item) AgentStream {
	return AgentStream{"agent.stream", agentID, epoch, item}
}

type AgentTimeline struct {
	Type     string `json:"type"`
	ID       string `json:"id"`
	AgentID  string `json:"agentId"`
	Epoch    int64  `json:"epoch"`
	Items    []Item `json:"items"`
	HasOlder bool   `json:"hasOlder"`
	MaxSeq   int64  `json:"maxSeq"`
}

func NewAgentTimeline(id, agentID string, epoch int64, items []Item, hasOlder bool, maxSeq int64) AgentTimeline {
	if items == nil {
		items = []Item{}
	}
	return AgentTimeline{"agent.timeline", id, agentID, epoch, items, hasOlder, maxSeq}
}

type PermissionRequested struct {
	Type    string            `json:"type"`
	Request PermissionRequest `json:"request"`
}

func NewPermissionRequest(r PermissionRequest) PermissionRequested {
	return PermissionRequested{"permission.request", r}
}

type PermissionResolved struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	Decision  string `json:"decision"`
}

func NewPermissionResolved(requestID, decision string) PermissionResolved {
	return PermissionResolved{"permission.resolved", requestID, decision}
}

type Ack struct {
	Type string `json:"type"`
	ID   string `json:"id"`
	// TicketID is the ticket board.save wrote.
	TicketID string `json:"ticketId,omitempty"`
	// The design verbs' results: the design or folder written, its content revision and the catalog version after.
	DesignID       string `json:"designId,omitempty"`
	FolderID       string `json:"folderId,omitempty"`
	ContentRev     int64  `json:"contentRev,omitempty"`
	CatalogVersion int64  `json:"catalogVersion,omitempty"`
}

func NewAck(id string) Ack { return Ack{Type: "ack", ID: id} }

type Error struct {
	Type    string `json:"type"`
	ID      string `json:"id,omitempty"`
	Message string `json:"message"`
	Code    string `json:"code,omitempty"`
	Detail  string `json:"detail,omitempty"`
	// Count is how many commits an unpushed_commits refusal would lose.
	Count int `json:"count,omitempty"`
	// Path is the worktree a teardown_failed names.
	Path string `json:"path,omitempty"`
}

func (e *Error) Error() string { return e.Message }

func NewError(id, message string) Error { return Error{Type: "error", ID: id, Message: message} }

// NewErrorCode is an error the client acts on by code, not by message.
func NewErrorCode(id, code, message string) Error {
	return Error{Type: "error", ID: id, Message: message, Code: code}
}

func NewCodedError(id, code, message, detail string) Error {
	return Error{Type: "error", ID: id, Message: message, Code: code, Detail: detail}
}

type HostState struct {
	Tailnet      bool `json:"tailnet"`
	KeepingAwake bool `json:"keepingAwake"`
	// Terminals is the owner setting phone.terminals: phones may type into, open and close terminals.
	Terminals bool `json:"terminals"`
	// UpgradeFailed is the version pocketd last failed to upgrade to.
	UpgradeFailed string `json:"upgradeFailed,omitempty"`
}

type HostChanged struct {
	Type string    `json:"type"`
	Host HostState `json:"host"`
}

func NewHostChanged(h HostState) HostChanged { return HostChanged{"host.changed", h} }
