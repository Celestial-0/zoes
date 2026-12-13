package wsserver

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"log"
	"slices"
	"time"

	"pocketd/internal/hostlink"
	"pocketd/internal/ops"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func (c *conn) hostLinksHello() {
	if c.s.HostLinks == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapHostLinks) {
		return
	}
	if c.stopHostLinks == nil {
		feed, stop := c.s.HostLinks.Subscribe()
		c.stopHostLinks = stop
		go c.forward(feed)
	}
	if list, err := c.s.HostLinks.Snapshot(); err == nil {
		c.send(list)
	}
}

func (c *conn) hostLinksVerb(m proto.ClientMessage) error {
	if c.s.HostLinks == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapHostLinks) {
		return proto.ErrMalformed
	}
	if m.Type == "host.links.configure" {
		if c.clientID != "pocketd-host-link" {
			return errors.New("Only the Mac's host connection configures a direct link")
		}
		public, err := c.s.HostLinks.Configure(c.ctx, *m.DirectLink, c.ownerID())
		if err != nil {
			return err
		}
		c.send(proto.DirectLinkConfigured{Type: "host.links.configured", ID: m.ID, PublicKey: public})
		return nil
	}
	if m.Type == "host.links.set" {
		if err := c.setHostLink(m.From, m.HostID, m.Enabled); err != nil {
			return err
		}
		c.send(proto.NewAck(m.ID))
	}
	list, err := c.s.HostLinks.Snapshot()
	if err == nil {
		c.send(list)
	}
	return err
}

func (c *conn) linkConfigure(ctx context.Context, host string, config proto.DirectLinkConfig) (proto.DirectLinkConfigured, error) {
	raw, err := c.s.Hosts.Manager.Call(ctx, host, "host.links.configured", map[string]any{"type": "host.links.configure", "config": config})
	var r proto.DirectLinkConfigured
	if err == nil {
		err = json.Unmarshal(raw, &r)
	}
	return r, err
}

func (c *conn) setHostLink(source, target string, enabled bool) error {
	if c.s.Hosts == nil || source == "" || target == "" || source == target {
		return errors.New("A direct link needs two different hosts")
	}
	names := map[string]string{}
	for _, id := range []string{source, target} {
		found := false
		for _, h := range c.s.Hosts.Manager.List() {
			if h.ID == id && !h.Windows && h.Boat == "" {
				found = true
				names[id] = h.Name
			}
		}
		if !found {
			return errors.New("That SSH host isn't linked")
		}
	}
	records, err := c.s.HostLinks.Records("pair")
	if err != nil {
		return err
	}
	var r hostlink.Record
	for _, existing := range records {
		if existing.SourceID == source && existing.TargetID == target {
			r = existing
		}
	}
	if r.ID == "" {
		if !enabled {
			return nil
		}
		var b [16]byte
		if _, err := rand.Read(b[:]); err != nil {
			return err
		}
		r = hostlink.Record{ID: hex.EncodeToString(b[:]), SourceID: source, TargetID: target, Role: "pair", SourceName: names[source], TargetName: names[target], LastUsed: time.Now().UnixMilli()}
	}
	config := proto.DirectLinkConfig{ID: r.ID, SourceID: source, TargetID: target, SourceName: names[source], TargetName: names[target]}
	log.Printf("host-link: source=%q target=%q enabled=%v allowed_by=%q", source, target, enabled, c.ownerID())
	if !enabled {
		config.Action = "revoke"
		// Destination revocation is the security boundary, even if the source is offline.
		if _, err := c.linkConfigure(c.ctx, target, config); err != nil {
			return err
		}
		if _, err := c.linkConfigure(c.ctx, source, config); err != nil {
			log.Printf("host-link: source revoke %q: %v", source, err)
		}
		r.Enabled = false
	} else {
		identities := map[string]string{}
		for _, id := range []string{source, target} {
			status, err := c.s.Hosts.Manager.Operation(c.ctx, id, ops.Msg{Op: "status"})
			if err != nil {
				return err
			}
			if status.Status == nil || status.Status.HostID == "" || status.Status.HostID == c.s.HostID {
				return errors.New("A direct link cannot use this Mac")
			}
			identities[id] = status.Status.HostID
		}
		if identities[source] == identities[target] {
			return errors.New("A direct link needs two different hosts")
		}
		destination, err := c.s.Hosts.Manager.DirectDestination(c.ctx, target)
		if err != nil {
			return err
		}
		config.Action = "key"
		key, err := c.linkConfigure(c.ctx, source, config)
		if err != nil {
			return err
		}
		config.Action, config.PublicKey = "accept", key.PublicKey
		policy, err := c.s.MachinePolicy.Get(target)
		if err != nil {
			return err
		}
		config.Policy = &policy
		if _, err = c.linkConfigure(c.ctx, target, config); err != nil {
			return err
		}
		config.Action, config.PublicKey, config.Policy, config.Destination = "connect", "", nil, destination
		if _, err = c.linkConfigure(c.ctx, source, config); err != nil {
			config.Action, config.Destination = "revoke", nil
			_, _ = c.linkConfigure(context.WithoutCancel(c.ctx), target, config)
			return err
		}
		r.Enabled, r.LastUsed = true, time.Now().UnixMilli()
	}
	r.SourceName, r.TargetName = names[source], names[target]
	if err := c.s.HostLinks.Save(r, c.ownerID()); err != nil {
		return err
	}
	return c.s.HostLinks.Publish()
}
