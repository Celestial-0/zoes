package wsserver

import (
	"context"
	"slices"
	"time"

	"pocketd/internal/peer"
	"pocketd/internal/projectsetup"
	"pocketd/internal/proto"
)

const setupCancelWait = 15 * time.Second

// setupVerb serves project.setup, project.unbundle and project.setup.cancel to the owner, and project.setup.check
// under its own cap; without the cap they are unknown, and so are a setup's files without theirs. A setup is
// answered with an ack once it runs; what follows is pushed with its requestId.
func (c *conn) setupVerb(m proto.ClientMessage) error {
	if c.s.Setup == nil || !c.who.Has(peer.Own) {
		return proto.ErrMalformed
	}
	if m.Type == "project.setup.check" {
		if !slices.Contains(c.caps, proto.CapProjectSetupCheck) {
			return proto.ErrMalformed
		}
		c.send(proto.NewAck(m.ID))
		// A check waits on the network; the conn's other messages don't wait.
		go func() {
			access, reason := c.s.Setup.Check(context.Background(), m.Origin)
			c.send(proto.NewSetupChecked(m.RequestID, access, reason))
		}()
		return nil
	}
	if !slices.Contains(c.caps, proto.CapProjectSetup) || m.StageDir != "" && !slices.Contains(c.caps, proto.CapProjectSetupFiles) {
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
	req := projectsetup.Request{ID: m.RequestID, Origin: m.Origin, Path: m.Path, Branch: m.Branch, Bundle: m.Bundle, Files: m.StageDir}
	if err := c.s.Setup.Start(req, c.send); err != nil {
		return err
	}
	c.send(proto.NewAck(m.ID))
	return nil
}

// ignoredVerb serves project.ignored.list to the owner for a registered project or worktree; without the cap it is
// unknown. Git takes a while on a big repo, so the conn's other messages don't wait.
func (c *conn) ignoredVerb(m proto.ClientMessage) error {
	if c.s.Ignored == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapProjectIgnored) {
		return proto.ErrMalformed
	}
	if err := c.gitTree(m.Path); err != nil {
		return err
	}
	go func() {
		files, err := c.s.Ignored(m.Path)
		if err != nil {
			c.send(errorReply(m.ID, err))
			return
		}
		c.send(proto.NewProjectIgnored(m.ID, files))
	}()
	return nil
}
