// Package broker holds approvals open until the phone or the desktop answers.
package broker

import (
	"cmp"
	"context"
	"crypto/rand"
	"encoding/hex"
	"maps"
	"slices"
	"sync"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proto"
)

// Timeout is how long a watched session's request waits for an answer before it is denied.
var Timeout = 10 * time.Minute

// UnattendedTimeout is how long a request from a run nobody watches (an automation's) waits before it is denied.
var UnattendedTimeout = 24 * time.Hour

type pending struct {
	seq    int
	req    proto.PermissionRequest
	key    string
	answer chan Answer
}

// Answer is the phone's reply. Option is one of the request's Options;
// Message is feedback sent with a deny; Answers answer an AskUserQuestion,
// keyed by question.
type Answer struct {
	Decision, Option, Message string
	Who                       string
	Answers                   map[string]string
}

type Broker struct {
	// OnAsk runs after each new request is shown, outside the lock. Set it before the first Ask.
	OnAsk func(proto.PermissionRequest)
	// OnClose runs after a request closes, answered or not, outside the lock. Set it before the first Ask.
	OnClose func(proto.PermissionRequest)

	mu   sync.Mutex
	hub  *hub.Hub
	seq  int
	open map[string]*pending
}

// newRequestID is random so a phone can't answer a request it was never shown.
func newRequestID() string {
	b := make([]byte, 16)
	rand.Read(b)
	return hex.EncodeToString(b)
}

func New(h *hub.Hub) *Broker { return &Broker{hub: h, open: map[string]*pending{}} }

// Ask shows req on every phone and returns its answer, whose Decision is
// "allow" or "deny", or "" when the desktop answered first (see Dismiss).
// key identifies the same request as seen by the provider, so Dismiss can
// find it. Ask assigns req.RequestID. It is denied after Timeout.
func (b *Broker) Ask(ctx context.Context, req proto.PermissionRequest, key string) Answer {
	return b.AskFor(ctx, req, key, Timeout)
}

// AskFor is Ask with its own deadline, after which the request is denied.
func (b *Broker) AskFor(ctx context.Context, req proto.PermissionRequest, key string, timeout time.Duration) Answer {
	b.mu.Lock()
	b.seq++
	req.RequestID = newRequestID()
	p := &pending{seq: b.seq, req: req, key: key, answer: make(chan Answer, 1)}
	b.open[p.req.RequestID] = p
	// Publishing under the lock keeps a phone from seeing or resolving the
	// request before every other phone has been told about it.
	b.hub.Publish(proto.NewPermissionRequest(p.req))
	b.mu.Unlock()
	if b.OnAsk != nil {
		b.OnAsk(p.req)
	}

	timer := time.NewTimer(timeout)
	defer timer.Stop()
	select {
	case d := <-p.answer:
		return d
	case <-ctx.Done():
		return b.giveUp(p, "")
	case <-timer.C:
		return b.giveUp(p, "deny")
	}
}

// giveUp denies p unless an answer already won the race to close it.
func (b *Broker) giveUp(p *pending, decision string) Answer {
	if _, ok := b.finish(p.req.RequestID, "deny"); !ok {
		return <-p.answer
	}
	return Answer{Decision: decision}
}

// finish closes the request for every phone; false if it was already closed.
func (b *Broker) finish(requestID, decision string) (*pending, bool) {
	b.mu.Lock()
	p, ok := b.open[requestID]
	delete(b.open, requestID)
	b.mu.Unlock()
	if ok {
		b.hub.Publish(proto.NewPermissionResolved(requestID, decision))
		if b.OnClose != nil {
			b.OnClose(p.req)
		}
	}
	return p, ok
}

func (b *Broker) Resolve(requestID string, a Answer) bool {
	p, ok := b.finish(requestID, a.Decision)
	if ok {
		p.answer <- a
	}
	return ok
}

// Dismiss closes the oldest open request with key, which the desktop
// already answered; its Ask returns "".
func (b *Broker) Dismiss(key, decision string) {
	for _, id := range b.match(func(p *pending) bool { return p.key == key }) {
		if p, ok := b.finish(id, decision); ok {
			p.answer <- Answer{}
			return
		}
	}
}

// DenyAll denies every open request agentID asked or that shows on agentID's chat.
func (b *Broker) DenyAll(agentID string) {
	for _, id := range b.match(func(p *pending) bool { return p.req.AgentID == agentID || p.req.FromAgentID == agentID }) {
		b.Resolve(id, Answer{Decision: "deny"})
	}
}

// Asker is the session that asked req: the member for a request re-published on its chain root, else the
// session it shows on.
func Asker(req proto.PermissionRequest) string {
	return cmp.Or(req.FromAgentID, req.AgentID)
}

func (b *Broker) match(ok func(*pending) bool) []string {
	var ids []string
	for _, p := range b.sorted() {
		if ok(p) {
			ids = append(ids, p.req.RequestID)
		}
	}
	return ids
}

func (b *Broker) Open() []proto.PermissionRequest {
	out := []proto.PermissionRequest{}
	for _, p := range b.sorted() {
		out = append(out, p.req)
	}
	return out
}

func (b *Broker) sorted() []*pending {
	b.mu.Lock()
	all := slices.Collect(maps.Values(b.open))
	b.mu.Unlock()
	slices.SortFunc(all, func(x, y *pending) int { return x.seq - y.seq })
	return all
}
