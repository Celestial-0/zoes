package wsserver

import (
	"errors"
	"slices"

	"pocketd/internal/broker"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func (c *conn) machineIDs() []string {
	ids := []string{""}
	if c.s.Hosts != nil {
		for _, h := range c.s.Hosts.Manager.List() {
			ids = append(ids, h.ID)
		}
	}
	if c.s.HostLinks != nil {
		links, _ := c.s.HostLinks.Records("in")
		for _, link := range links {
			if !slices.Contains(ids, link.SourceID) {
				ids = append(ids, link.SourceID)
			}
		}
	}
	return ids
}
func (c *conn) machinePolicyHello() {
	if c.s.MachinePolicy == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapMachinePolicy) {
		if c.stopMachinePolicy != nil {
			c.stopMachinePolicy()
			c.stopMachinePolicy = nil
		}
		return
	}
	if c.stopMachinePolicy == nil {
		feed, stop := c.s.MachinePolicy.Subscribe()
		stopClient := c.s.MachinePolicy.Client()
		c.stopMachinePolicy = func() { stopClient(); stop() }
		go c.forward(feed)
	}
	c.machinePolicySnapshot()
}
func (c *conn) machinePolicyVerb(m proto.ClientMessage) error {
	if c.s.MachinePolicy == nil || !slices.Contains(c.caps, proto.CapMachinePolicy) {
		return proto.ErrMalformed
	}
	if m.Type == "machine.policy.set" {
		if !slices.Contains(c.machineIDs(), m.MachinePolicy.MachineID) {
			return errors.New("That machine isn't linked")
		}
		if c.s.HostLinks != nil && c.s.Hosts != nil {
			links, err := c.s.HostLinks.Records("pair")
			if err != nil {
				return err
			}
			for _, link := range links {
				if link.Enabled && link.TargetID == m.MachinePolicy.MachineID {
					_, err := c.linkConfigure(c.ctx, link.TargetID, proto.DirectLinkConfig{Action: "policy", ID: link.ID, SourceID: link.SourceID, TargetID: link.TargetID, Policy: m.MachinePolicy})
					if err != nil {
						return err
					}
				}
			}
		}
		if err := c.s.MachinePolicy.Set(*m.MachinePolicy, c.ownerID()); err != nil {
			return err
		}
		c.send(proto.NewAck(m.ID))
	}
	list, err := c.s.MachinePolicy.List()
	if err != nil {
		return err
	}
	c.send(list)
	return nil
}
func (c *conn) resolveMachine(m proto.ClientMessage) (bool, error) {
	if m.Type != "permission.resolve" {
		return false, nil
	}
	for _, r := range c.s.Broker.Open() {
		if r.RequestID == m.RequestID && r.Machine != nil {
			if !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapMachinePolicy) {
				return true, errors.New("Machine approvals need an owner client with machine permission cards")
			}
			if m.Option != "" && m.Option != "always" {
				return true, proto.ErrMalformed
			}
			if m.Decision != "allow" && m.Decision != "deny" || m.Option == "always" && m.Decision != "allow" {
				return true, proto.ErrMalformed
			}
			if m.Option == "always" && (r.Machine.ProjectID == "" || r.Machine.Action == "link" || r.Machine.Action == "unlink" || r.Machine.Action == "send") {
				return true, proto.ErrMalformed
			}
			who := c.ownerID()
			if !c.s.Broker.Resolve(m.RequestID, broker.Answer{Decision: m.Decision, Option: m.Option, Who: who}) {
				return true, errors.New("Machine request is no longer open")
			}
			c.send(proto.NewAck(m.ID))
			return true, nil
		}
	}
	return false, nil
}

func (c *conn) ownerID() string {
	if c.who.TokenID != "" {
		return "owner:" + c.who.TokenID
	}
	return "owner:" + c.key
}

func (c *conn) machinePolicySnapshot() {
	if c.s.MachinePolicy == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapMachinePolicy) {
		return
	}
	if list, err := c.s.MachinePolicy.List(); err == nil {
		c.send(list)
	}
}
