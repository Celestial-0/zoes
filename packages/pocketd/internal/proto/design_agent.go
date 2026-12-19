package proto

import (
	"maps"
	"slices"
	"unicode/utf8"
)

// CapDesignAgent gates the messages an agent's Design tools use: design.bind, design.review, design.reviewResult,
// design.reviewCancel and design.activity. pocketd offers it to a local owner desktop that has design.v1.
const CapDesignAgent = "design-agent.v1"

func init() { ServerCaps = append(ServerCaps, CapDesignAgent) }

const (
	maxReviewCaptures = 4
	maxReviewTargets  = 8
	maxSelector       = 1024
	maxReviewReason   = 200
	maxReviewPath     = 4096
	maxViewportSide   = 8192
	maxPixelSide      = 32768
)

// Activity phases. A phase other than the last three starts or continues an operation; those end it.
const (
	DesignPhaseInspect   = "inspect"
	DesignPhaseEdit      = "edit"
	DesignPhaseSaved     = "saved"
	DesignPhaseDone      = "done"
	DesignPhaseFailed    = "failed"
	DesignPhaseCancelled = "cancelled"
)

// DesignPhaseEnds says whether phase is the last an operation sends.
func DesignPhaseEnds(phase string) bool {
	return phase == DesignPhaseDone || phase == DesignPhaseFailed || phase == DesignPhaseCancelled
}

// Review result statuses.
const (
	DesignReviewOK          = "ok"
	DesignReviewUnavailable = "unavailable"
	DesignReviewStale       = "stale"
)

var designAgentVerbs = map[string]verbDecoder{
	"design.bind": func(f fields, m *ClientMessage) bool {
		return f.get("designId", &m.DesignID) && m.DesignID != "" && f.get("agentId", &m.AgentID) && m.AgentID != ""
	},
	"design.reviewResult": func(f fields, m *ClientMessage) bool {
		r := &DesignReviewResult{}
		if !f.get("status", &r.Status) || !f.get("designId", &r.DesignID) || r.DesignID == "" || !f.designInt("contentRev", &r.ContentRev) ||
			(f.has("reason") && !f.get("reason", &r.Reason)) || (f.has("captures") && !f.get("captures", &r.Captures)) {
			return false
		}
		m.ReviewResult = r
		return r.valid()
	},
}

// DesignAgentVerbs are the verbs CapDesignAgent adds.
func DesignAgentVerbs() []string { return slices.Sorted(maps.Keys(designAgentVerbs)) }

// DesignViewport is a CSS viewport a page is laid out in before it is captured.
type DesignViewport struct {
	Name   string `json:"name"`
	Width  int    `json:"width"`
	Height int    `json:"height"`
}

// DesignBox is an element's bounds in CSS pixels, relative to the page's top left.
type DesignBox struct {
	X      float64 `json:"x"`
	Y      float64 `json:"y"`
	Width  float64 `json:"width"`
	Height float64 `json:"height"`
}

// DesignTargetMeasure is what a selector matched in one capture. Box is set only for a unique match.
type DesignTargetMeasure struct {
	Selector string     `json:"selector"`
	Matches  int        `json:"matches"`
	Box      *DesignBox `json:"box,omitempty"`
}

// DesignCapture is one viewport's PNG, a file the desktop wrote on this computer, not bytes on the socket.
type DesignCapture struct {
	Viewport    DesignViewport        `json:"viewport"`
	Path        string                `json:"path"`
	PixelWidth  int                   `json:"pixelWidth"`
	PixelHeight int                   `json:"pixelHeight"`
	Targets     []DesignTargetMeasure `json:"targets,omitempty"`
}

// DesignReviewResult answers design.review. ContentRev is the revision the desktop looked at: the one asked for when
// Status is ok, the one it has when stale. Reason explains an unavailable.
type DesignReviewResult struct {
	Status     string          `json:"status"`
	DesignID   string          `json:"designId"`
	ContentRev int64           `json:"contentRev"`
	Reason     string          `json:"reason,omitempty"`
	Captures   []DesignCapture `json:"captures,omitempty"`
}

func (r *DesignReviewResult) valid() bool {
	if utf8.RuneCountInString(r.Reason) > maxReviewReason || !utf8.ValidString(r.Reason) || len(r.DesignID) > 64 {
		return false
	}
	switch r.Status {
	case DesignReviewOK:
		if len(r.Captures) == 0 || len(r.Captures) > maxReviewCaptures {
			return false
		}
		for _, c := range r.Captures {
			if !c.valid() {
				return false
			}
		}
		return true
	case DesignReviewUnavailable:
		return r.Reason != "" && len(r.Captures) == 0
	case DesignReviewStale:
		return len(r.Captures) == 0
	}
	return false
}

func (c DesignCapture) valid() bool {
	if len(c.Viewport.Name) == 0 || len(c.Viewport.Name) > 32 || !within(c.Viewport.Width, maxViewportSide) || !within(c.Viewport.Height, maxViewportSide) ||
		c.Path == "" || len(c.Path) > maxReviewPath || !within(c.PixelWidth, maxPixelSide) || !within(c.PixelHeight, maxPixelSide) || len(c.Targets) > maxReviewTargets {
		return false
	}
	for _, t := range c.Targets {
		if t.Selector == "" || len(t.Selector) > maxSelector || !utf8.ValidString(t.Selector) || t.Matches < 0 || t.Matches > 100000 || (t.Box != nil && t.Matches != 1) {
			return false
		}
	}
	return true
}

func within(n, hi int) bool { return n >= 1 && n <= hi }

// DesignReview asks the desktop presenting a design to capture the revision in each viewport and measure the targets.
// Deadline is Unix milliseconds. A desktop that isn't presenting that revision answers unavailable or stale.
type DesignReview struct {
	Type       string           `json:"type"`
	ID         string           `json:"id"`
	AgentID    string           `json:"agentId"`
	DesignID   string           `json:"designId"`
	ContentRev int64            `json:"contentRev"`
	Viewports  []DesignViewport `json:"viewports"`
	Targets    []string         `json:"targets,omitempty"`
	Deadline   int64            `json:"deadline"`
}

func NewDesignReview(id, agentID, designID string, rev int64, viewports []DesignViewport, targets []string, deadline int64) DesignReview {
	return DesignReview{"design.review", id, agentID, designID, rev, viewports, targets, deadline}
}

// DesignReviewCancel tells the desktop to drop the review with that id; it has no answer.
type DesignReviewCancel struct {
	Type string `json:"type"`
	ID   string `json:"id"`
}

func NewDesignReviewCancel(id string) DesignReviewCancel {
	return DesignReviewCancel{"design.reviewCancel", id}
}

// DesignTarget names the element an operation is on, by the selector the agent gave. It is only a pointer to
// follow; the desktop decides whether it resolves to one element.
type DesignTarget struct {
	Selector string `json:"selector"`
}

// DesignActivity is what an agent is doing to a design right now, for the desktop to draw as a pointer. It is
// transient: it is never in a timeline, the catalog feed or a reconnect replay. Seq grows within an operation; a
// receiver drops an older one, and anything after the operation's last phase.
type DesignActivity struct {
	Type        string        `json:"type"`
	HostID      string        `json:"hostId"`
	DesignID    string        `json:"designId"`
	ContentRev  int64         `json:"contentRev"`
	AgentID     string        `json:"agentId"`
	OperationID string        `json:"operationId"`
	Seq         int           `json:"seq"`
	Phase       string        `json:"phase"`
	Target      *DesignTarget `json:"target,omitempty"`
}

func NewDesignActivity(hostID, designID string, rev int64, agentID, operationID string, seq int, phase, selector string) DesignActivity {
	a := DesignActivity{"design.activity", hostID, designID, rev, agentID, operationID, seq, phase, nil}
	if selector != "" {
		a.Target = &DesignTarget{selector}
	}
	return a
}

// ValidSelector says whether s can name a target: short, UTF-8, free of control characters.
func ValidSelector(s string) bool {
	if s == "" || len(s) > maxSelector || !utf8.ValidString(s) {
		return false
	}
	for _, r := range s {
		if r < ' ' || r == 0x7f {
			return false
		}
	}
	return true
}
