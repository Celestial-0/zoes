package wsserver

import (
	"context"
	"encoding/json"
	"slices"

	"github.com/coder/websocket"
	"pocketd/internal/design"
	"pocketd/internal/designagent"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/worktree"
)

// helloDesignAgent registers this connection as a desktop that can be asked to review a design, once it negotiated
// design-agent.v1, and withdraws it when a later hello no longer has the cap.
func (c *conn) helloDesignAgent() {
	if c.s.DesignAgent == nil || !slices.Contains(c.caps, proto.CapDesignAgent) {
		if c.stopDesignAgent != nil {
			c.stopDesignAgent()
			c.stopDesignAgent, c.designDesktop = nil, nil
		}
		return
	}
	if c.designDesktop != nil {
		return
	}
	c.designDesktop = &designagent.Desktop{Done: c.ctx.Done(), Send: func(ctx context.Context, msg any) error {
		raw, err := json.Marshal(msg)
		if err != nil {
			return err
		}
		return c.ws.Write(ctx, websocket.MessageText, raw)
	}}
	c.stopDesignAgent = c.s.DesignAgent.Connect(c.designDesktop)
}

func (c *conn) designAgentVerb(m proto.ClientMessage) error {
	if c.s.Design == nil || c.designDesktop == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapDesign) || !slices.Contains(c.caps, proto.CapDesignAgent) {
		return proto.ErrMalformed
	}
	if m.Type == "design.reviewResult" {
		c.s.DesignAgent.Answer(c.designDesktop, m.ID, *m.ReviewResult)
		c.send(proto.NewAck(m.ID))
		return nil
	}
	r, err := c.designBind(m)
	if err != nil {
		c.send(designError(m.ID, err))
		return nil
	}
	ack := proto.NewAck(m.ID)
	ack.DesignID, ack.ContentRev = r.DesignID, r.ContentRev
	c.send(ack)
	return nil
}

// designBind binds the chat to the design, if the design is in the project the chat's folder belongs to, and
// makes this desktop the one that presents it.
func (c *conn) designBind(m proto.ClientMessage) (design.Result, error) {
	cwd, ok := c.agentCwd(m.AgentID)
	if !ok || c.s.Registry == nil {
		return design.Result{}, design.ErrNoProject
	}
	project, _, ok := worktree.Belong(c.s.Registry.Load(), cwd)
	if !ok {
		return design.Result{}, design.ErrNoProject
	}
	r, err := c.s.Design.Bind(design.Access{AgentID: m.AgentID, ProjectID: project}, m.DesignID)
	if err != nil {
		return design.Result{}, err
	}
	c.s.DesignAgent.Present(c.designDesktop, m.AgentID)
	return r, nil
}
