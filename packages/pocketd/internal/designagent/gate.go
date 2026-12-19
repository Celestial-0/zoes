package designagent

import (
	"sync"

	"pocketd/internal/proto"
)

// Gate decides which activity events may go out. A chat has one current operation: starting another replaces it,
// and the replaced one's events are dropped. Within it an event passes only with a seq above the last that passed,
// and nothing passes after its last phase.
type Gate struct {
	mu  sync.Mutex
	ops map[string]*gated // by agent
}

type gated struct {
	id    string
	seq   int
	ended bool
}

// Begin makes operationID the chat's current operation.
func (g *Gate) Begin(agentID, operationID string) {
	g.mu.Lock()
	defer g.mu.Unlock()
	if g.ops == nil {
		g.ops = map[string]*gated{}
	}
	g.ops[agentID] = &gated{id: operationID}
}

// Admit says whether ev may be sent, and counts it as seen if so.
func (g *Gate) Admit(ev proto.DesignActivity) bool {
	g.mu.Lock()
	defer g.mu.Unlock()
	op := g.ops[ev.AgentID]
	if op == nil || op.id != ev.OperationID || op.ended || ev.Seq <= op.seq {
		return false
	}
	op.seq = ev.Seq
	op.ended = proto.DesignPhaseEnds(ev.Phase)
	return true
}
