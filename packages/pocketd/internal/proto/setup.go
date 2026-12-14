package proto

// CapProjectSetup gates project.setup, project.unbundle and project.setup.cancel, for owner conns only: the
// machine clones a project, or unpacks a bundle the desktop copied to it, and lists the folder as a project.
const CapProjectSetup = "project-setup.v1"

// CapProjectSetupCheck gates project.setup.check, for owner conns only: whether the machine can read a repository,
// asked before a setup is.
const CapProjectSetupCheck = "project-setup-check.v1"

// CapProjectSetupFiles gates the files of project.setup and project.unbundle, for owner conns only: a folder on the
// machine whose files are copied into the new checkout.
const CapProjectSetupFiles = "project-setup-files.v1"

// CapProjectIgnored gates project.ignored.list, for owner conns only: the files of a project that git doesn't
// track and a move or a setup may carry over.
const CapProjectIgnored = "project-ignored.v1"

const (
	SetupConnect  = "connect"
	SetupClone    = "clone"
	SetupCheckout = "checkout"
	SetupUnpack   = "unpack"
)

const (
	SetupWaiting = "waiting"
	SetupNow     = "now"
	SetupDone    = "done"
	SetupFailed  = "failed"
)

// The kinds of a failed setup. no-access is a host that can't read the repository, for the desktop to offer a
// sign-in or a copy; other has its reason in one line.
const (
	SetupNoAccess = "no-access"
	SetupOther    = "other"
)

// The access a check finds: SetupAccessOK, or what a failed setup's kind would be.
const SetupAccessOK = "ok"

const maxRequestID = 64

var setupVerbs = map[string]verbDecoder{
	"project.setup": func(f fields, m *ClientMessage) bool {
		return f.text("requestId", &m.RequestID) && len(m.RequestID) <= maxRequestID && f.text("origin", &m.Origin) &&
			f.optionalString("path", &m.Path) && f.optionalString("branch", &m.Branch) && f.optionalString("files", &m.StageDir)
	},
	"project.unbundle": func(f fields, m *ClientMessage) bool {
		return f.text("requestId", &m.RequestID) && len(m.RequestID) <= maxRequestID && f.text("bundle", &m.Bundle) && f.text("origin", &m.Origin) &&
			f.optionalString("path", &m.Path) && f.optionalString("branch", &m.Branch) && f.optionalString("files", &m.StageDir)
	},
	"project.setup.check": func(f fields, m *ClientMessage) bool {
		return f.text("requestId", &m.RequestID) && len(m.RequestID) <= maxRequestID && f.text("origin", &m.Origin)
	},
	"project.ignored.list": func(f fields, m *ClientMessage) bool { return f.text("path", &m.Path) },
	"project.setup.cancel": func(f fields, m *ClientMessage) bool {
		return f.text("requestId", &m.RequestID) && len(m.RequestID) <= maxRequestID
	},
}

// SetupProgress is a step of a setup under way. Every step is sent once as waiting when the setup starts, then as
// now and done in turn; failed ends the setup. Bytes is the size of what the clone or unpack wrote, on its done.
// The setup's pushes carry its requestId, not an id, so none of them answers a request.
type SetupProgress struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	Step      string `json:"step"`
	State     string `json:"state"`
	Bytes     int64  `json:"bytes,omitempty"`
}

func NewSetupProgress(requestID, step, state string, bytes int64) SetupProgress {
	return SetupProgress{"project.setup.progress", requestID, step, state, bytes}
}

// SetupResult ends a setup that worked: the folder is a project in registry.list under ProjectID.
type SetupResult struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	ProjectID string `json:"projectId"`
	Path      string `json:"path"`
}

func NewSetupResult(requestID, projectID, path string) SetupResult {
	return SetupResult{"project.setup.done", requestID, projectID, path}
}

// SetupFailure ends a setup that didn't. Step is the one that failed, empty when none had started; Kind is
// SetupNoAccess or SetupOther; Reason is one line, safe to show.
type SetupFailure struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	Step      string `json:"step,omitempty"`
	Kind      string `json:"kind"`
	Reason    string `json:"reason"`
}

func NewSetupFailure(requestID, step, kind, reason string) SetupFailure {
	return SetupFailure{"project.setup.failed", requestID, step, kind, reason}
}

// SetupCancelled ends a setup that project.setup.cancel stopped; the folder it began is gone.
type SetupCancelled struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
}

func NewSetupCancelled(requestID string) SetupCancelled {
	return SetupCancelled{"project.setup.cancelled", requestID}
}

// SetupChecked answers project.setup.check: Access is SetupAccessOK, SetupNoAccess or SetupOther; Reason is one
// line, safe to show, and empty when the access is ok. Like the setup's pushes it carries the requestId.
type SetupChecked struct {
	Type      string `json:"type"`
	RequestID string `json:"requestId"`
	Access    string `json:"access"`
	Reason    string `json:"reason"`
}

func NewSetupChecked(requestID, access, reason string) SetupChecked {
	return SetupChecked{"project.setup.checked", requestID, access, reason}
}

// IgnoredFile is a file of a project that git doesn't track: Path is relative to the project. Default marks the files
// a move carries when none are chosen: env files and the project's .worktreeinclude.
type IgnoredFile struct {
	Path    string `json:"path"`
	Size    int64  `json:"size"`
	Default bool   `json:"default,omitempty"`
}

// ProjectIgnored answers project.ignored.list.
type ProjectIgnored struct {
	Type  string        `json:"type"`
	ID    string        `json:"id"`
	Files []IgnoredFile `json:"files"`
}

func NewProjectIgnored(id string, files []IgnoredFile) ProjectIgnored {
	if files == nil {
		files = []IgnoredFile{}
	}
	return ProjectIgnored{"project.ignored", id, files}
}
