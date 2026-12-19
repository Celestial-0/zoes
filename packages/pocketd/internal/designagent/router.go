// Package designagent routes an agent's Design operations to the desktop presenting the design: review requests
// and the transient activity that draws the agent's pointer. A review is a request and an answer between pocketd and
// one desktop, like the browser's, and never goes through the transcript store.
package designagent

import (
	"context"
	"crypto/rand"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"pocketd/internal/proto"
)

// Why a review has no result, in Review.Reason.
const (
	ReasonNoDesktop     = "no_desktop"
	ReasonNotPresenting = "not_presenting"
	ReasonDeclined      = "declined"
	ReasonDisconnected  = "disconnected"
	ReasonTimeout       = "timeout"
	ReasonCancelled     = "cancelled"
	ReasonBusy          = "busy"
	ReasonBadAnswer     = "bad_answer"
	ReasonSavedSince    = "saved_since"
)

const (
	// DefaultTimeout is how long a review may take: render, settle, capture each viewport.
	DefaultTimeout = 30 * time.Second
	maxCaptureSize = 32 << 20
)

// Desktop is one connection that negotiated design-agent.v1. Done closes when the connection does.
type Desktop struct {
	Send func(ctx context.Context, msg any) error
	Done <-chan struct{}
}

type pending struct {
	desktop *Desktop
	reply   chan proto.DesignReviewResult
}

// Router knows which desktops are connected and which one presents which chat's design.
type Router struct {
	HostID string
	// Timeout is how long a review waits; zero is DefaultTimeout.
	Timeout time.Duration

	gate Gate
	mu   sync.Mutex
	// desktops are the connections that may be asked anything.
	desktops map[*Desktop]bool
	present  map[string]*Desktop // agent -> the desktop that bound it
	waiting  map[string]pending
	busy     map[string]bool
}

// Connect makes d eligible and returns what to call when it disconnects.
func (r *Router) Connect(d *Desktop) func() {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.desktops == nil {
		r.desktops = map[*Desktop]bool{}
		r.present = map[string]*Desktop{}
		r.waiting = map[string]pending{}
		r.busy = map[string]bool{}
	}
	r.desktops[d] = true
	return func() {
		r.mu.Lock()
		defer r.mu.Unlock()
		delete(r.desktops, d)
		for agent, p := range r.present {
			if p == d {
				delete(r.present, agent)
			}
		}
	}
}

// Present says d shows the chat's bound design, so its reviews and activity go there. The latest desktop to say so wins.
func (r *Router) Present(d *Desktop, agentID string) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.desktops[d] {
		r.present[agentID] = d
	}
}

// Answer settles the review id with d's result; one from any other connection, or for a review that already ended, is
// ignored.
func (r *Router) Answer(d *Desktop, id string, res proto.DesignReviewResult) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if p, ok := r.waiting[id]; ok && p.desktop == d {
		delete(r.waiting, id)
		p.reply <- res
	}
}

func (r *Router) pending() int {
	r.mu.Lock()
	defer r.mu.Unlock()
	return len(r.waiting)
}

func (r *Router) isBusy(agent string) bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.busy[agent]
}

// ReviewRequest is what an agent asks to see: the revision it must be shown at, in each viewport.
type ReviewRequest struct {
	AgentID    string
	DesignID   string
	ContentRev int64
	Viewports  []proto.DesignViewport
	Targets    []string
}

// Review is the outcome. Only Status ok has Captures, and only for the revision asked. For stale, ContentRev is the
// revision the other side has.
type Review struct {
	Status     string
	Reason     string
	Message    string
	ContentRev int64
	Captures   []proto.DesignCapture
}

func unavailable(reason, message string) Review {
	return Review{Status: proto.DesignReviewUnavailable, Reason: reason, Message: message}
}

// Review asks the desktop presenting the chat's design to capture the revision and waits for it, until Timeout or
// until ctx ends, whichever is first.
func (r *Router) Review(ctx context.Context, q ReviewRequest) Review {
	timeout := r.Timeout
	if timeout <= 0 {
		timeout = DefaultTimeout
	}
	ctx, stop := context.WithTimeout(ctx, timeout)
	defer stop()
	deadline, _ := ctx.Deadline()
	id := rand.Text()
	reply := make(chan proto.DesignReviewResult, 1)

	r.mu.Lock()
	d := r.present[q.AgentID]
	switch {
	case len(r.desktops) == 0:
		r.mu.Unlock()
		return unavailable(ReasonNoDesktop, "No Zoes desktop is connected to review this design")
	case d == nil:
		r.mu.Unlock()
		return unavailable(ReasonNotPresenting, "No desktop is showing this chat's design; open it in Zoes Design")
	case r.busy[q.AgentID]:
		r.mu.Unlock()
		return unavailable(ReasonBusy, "A review of this design is already running")
	}
	r.waiting[id] = pending{desktop: d, reply: reply}
	r.busy[q.AgentID] = true
	r.mu.Unlock()
	defer func() {
		r.mu.Lock()
		delete(r.waiting, id)
		delete(r.busy, q.AgentID)
		r.mu.Unlock()
	}()

	req := proto.NewDesignReview(id, q.AgentID, q.DesignID, q.ContentRev, q.Viewports, q.Targets, deadline.UnixMilli())
	if err := d.Send(ctx, req); err != nil {
		return unavailable(ReasonDisconnected, "The desktop couldn't be reached")
	}
	select {
	case res := <-reply:
		return check(q, res)
	case <-d.Done:
		return unavailable(ReasonDisconnected, "The desktop disconnected before it answered")
	case <-ctx.Done():
		cancelCtx, done := context.WithTimeout(context.WithoutCancel(ctx), time.Second)
		defer done()
		_ = d.Send(cancelCtx, proto.NewDesignReviewCancel(id))
		if errors.Is(ctx.Err(), context.DeadlineExceeded) {
			return unavailable(ReasonTimeout, "The desktop didn't answer in time")
		}
		return unavailable(ReasonCancelled, "The review was cancelled")
	}
}

// check turns a desktop's answer into an outcome, and an ok that isn't exactly what was asked into something else.
func check(q ReviewRequest, res proto.DesignReviewResult) Review {
	switch {
	case res.DesignID != q.DesignID:
		return unavailable(ReasonBadAnswer, "The desktop answered for another design")
	case res.Status == proto.DesignReviewStale || (res.Status == proto.DesignReviewOK && res.ContentRev != q.ContentRev):
		return Review{Status: proto.DesignReviewStale, ContentRev: res.ContentRev, Message: "The desktop shows another revision of this design"}
	case res.Status == proto.DesignReviewUnavailable:
		return Review{Status: proto.DesignReviewUnavailable, Reason: ReasonDeclined, Message: res.Reason}
	case res.Status != proto.DesignReviewOK || len(res.Captures) != len(q.Viewports):
		return unavailable(ReasonBadAnswer, "The desktop's capture doesn't cover the viewports asked")
	}
	for i, c := range res.Captures {
		if c.Viewport != q.Viewports[i] || !readable(c.Path) {
			return unavailable(ReasonBadAnswer, "The desktop's capture of the "+c.Viewport.Name+" viewport is missing")
		}
	}
	return Review{Status: proto.DesignReviewOK, ContentRev: res.ContentRev, Captures: res.Captures}
}

// readable says whether path is a PNG the desktop really wrote on this computer.
func readable(path string) bool {
	if !filepath.IsAbs(path) || !strings.EqualFold(filepath.Ext(path), ".png") {
		return false
	}
	info, err := os.Lstat(path)
	return err == nil && info.Mode().IsRegular() && info.Size() > 0 && info.Size() <= maxCaptureSize
}

// Operation is one tool call of an agent on a design, as the desktop's pointer shows it.
type Operation struct {
	r        *Router
	agentID  string
	designID string
	id       string

	mu  sync.Mutex
	seq int
}

// Start begins an operation; it replaces the chat's current one.
func (r *Router) Start(agentID, designID string, rev int64) *Operation {
	o := &Operation{r: r, agentID: agentID, designID: designID, id: rand.Text()}
	r.gate.Begin(agentID, o.id)
	return o
}

func (o *Operation) ID() string { return o.id }

// Emit tells the presenting desktop the operation is in phase, on selector when that is a valid one, at revision
// rev. It never blocks the tool for long, and says nothing when no desktop presents the chat.
func (o *Operation) Emit(phase, selector string, rev int64) {
	if !proto.ValidSelector(selector) {
		selector = ""
	}
	o.mu.Lock()
	defer o.mu.Unlock()
	o.seq++
	ev := proto.NewDesignActivity(o.r.HostID, o.designID, rev, o.agentID, o.id, o.seq, phase, selector)
	o.r.mu.Lock()
	d := o.r.present[o.agentID]
	o.r.mu.Unlock()
	if d == nil || !o.r.gate.Admit(ev) {
		return
	}
	ctx, stop := context.WithTimeout(context.Background(), 2*time.Second)
	defer stop()
	_ = d.Send(ctx, ev)
}
