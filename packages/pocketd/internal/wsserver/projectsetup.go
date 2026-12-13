package wsserver

import (
	"slices"
	"time"

	"pocketd/internal/peer"
	"pocketd/internal/projectsetup"
	"pocketd/internal/proto"
)

const setupCancelWait = 15 * time.Second

// setupVerb serves project.setup, project.unbundle and project.setup.cancel to the owner; without the cap they are
// unknown. A setup is answered with an ack once it runs; what follows is pushed with its requestId.
func (c *conn) setupVerb(m proto.ClientMessage) error {
	if c.s.Setup == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapProjectSetup) {
		return proto.ErrMalformed
	}
	if m.Type == "project.setup.cancel" {
		// The folder goes before the answer; the conn's other messages don't wait.
		go func() {
			c.s.Setup.Cancel(m.RequestID)
			c.s.Setup.Wait(m.RequestID, setupCancelWait)
			c.send(proto.NewAck(m.ID))
		}()
		return nil
	}
	req := projectsetup.Request{ID: m.RequestID, Origin: m.Origin, Path: m.Path, Branch: m.Branch, Bundle: m.Bundle}
	if err := c.s.Setup.Start(req, c.send); err != nil {
		return err
	}
	c.send(proto.NewAck(m.ID))
	return nil
}
