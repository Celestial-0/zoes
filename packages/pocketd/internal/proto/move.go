package proto

const CapSessionMove = "session-move.v1"

// CapSessionMoveOptions gates the files, worktree and into of session.move.
const CapSessionMoveOptions = "session-move-options.v1"

const maxMoveFiles = 1000

type MoveHeld struct {
	ID   string `json:"id"`
	Text string `json:"text"`
}
type SessionMove struct {
	RequestID     string     `json:"requestId"`
	AgentID       string     `json:"agentId"`
	MachineID     string     `json:"machineId"`
	MachineName   string     `json:"machineName"`
	SourceMachine string     `json:"sourceMachine"`
	SourceName    string     `json:"sourceName"`
	SourcePath    string     `json:"sourcePath"`
	Provider      string     `json:"provider"`
	State         string     `json:"state"`
	Step          string     `json:"step"`
	Commits       int        `json:"commits"`
	Files         int        `json:"files"`
	Bytes         int64      `json:"bytes"`
	NewAgentID    string     `json:"newAgentId,omitempty"`
	NewPath       string     `json:"newPath,omitempty"`
	Reason        string     `json:"reason,omitempty"`
	Detail        string     `json:"detail,omitempty"`
	MovedAt       int64      `json:"movedAt,omitempty"`
	SummaryOnly   bool       `json:"summaryOnly"`
	CanDelete     bool       `json:"canDelete"`
	OldDeleted    bool       `json:"oldDeleted"`
	NeedsConfirm  bool       `json:"needsConfirm"`
	Held          []MoveHeld `json:"held"`
	AskedBy       string     `json:"askedBy"`
	AllowedBy     string     `json:"allowedBy"`
}
type SessionMoveList struct {
	Type  string        `json:"type"`
	Moves []SessionMove `json:"moves"`
}

func NewSessionMoveList(m []SessionMove) SessionMoveList {
	if m == nil {
		m = []SessionMove{}
	}
	return SessionMoveList{"session.move.list", m}
}

type SessionMoveUpdate struct {
	Type string      `json:"type"`
	Move SessionMove `json:"move"`
}

func NewSessionMoveUpdate(m SessionMove) SessionMoveUpdate {
	return SessionMoveUpdate{"session.move.update", m}
}

var moveVerbs = map[string]verbDecoder{
	"session.move": func(f fields, m *ClientMessage) bool {
		return f.text("requestId", &m.RequestID) && ValidLocalID(m.RequestID) && len(m.RequestID) <= 64 && f.text("agentId", &m.AgentID) && f.get("machineId", &m.HostID) && f.get("now", &m.StartNow) &&
			f.optionalList("files", &m.MoveFiles) && len(m.MoveFiles) <= maxMoveFiles &&
			f.optionalString("worktree", &m.MoveWorktree) && f.optionalString("into", &m.MoveInto) && f.optionalBool("copy", &m.MoveCopy)
	},
	"session.move.list":   func(f fields, m *ClientMessage) bool { return true },
	"session.move.now":    moveID,
	"session.move.cancel": moveID,
	"session.move.retry":  moveID,
	"session.move.delete": func(f fields, m *ClientMessage) bool { return moveID(f, m) && f.get("force", &m.Force) },
}

func moveID(f fields, m *ClientMessage) bool {
	return f.text("requestId", &m.RequestID) && ValidLocalID(m.RequestID) && len(m.RequestID) <= 64
}
