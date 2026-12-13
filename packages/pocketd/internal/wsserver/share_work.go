package wsserver

import (
	"context"
	"errors"
	"slices"
	"time"

	"pocketd/internal/ops"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/sysstat"
)

func (c *conn) tasksHello() {
	if c.s.Tasks == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapShareWork) {
		return
	}
	if c.stopTasks == nil {
		feed, stop := c.s.Tasks.Subscribe()
		if c.clientID == "pocketd-host-link" {
			detach := c.s.Tasks.Attach(c.send)
			c.stopTasks = func() { detach(); stop() }
		} else {
			c.stopTasks = stop
		}
		go c.forward(feed)
	}
	c.tasksSnapshot()
}

func (c *conn) tasksVerb(m proto.ClientMessage) error {
	if c.s.Tasks == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapShareWork) {
		return proto.ErrMalformed
	}
	if m.Type == "task.bridge" {
		c.s.Tasks.Enable(m.Enabled)
		c.send(proto.NewAck(m.ID))
		return nil
	}
	if m.Type == "task.result" {
		c.s.Tasks.Reply(*m.TaskResult)
		c.send(proto.NewAck(m.ID))
		return nil
	}
	if m.Type == "machine.tasks.set" {
		if !slices.Contains(c.machineIDs(), m.MachineTasks.MachineID) {
			return errors.New("That machine isn't linked")
		}
		if err := c.s.Tasks.Set(*m.MachineTasks, c.ownerID()); err != nil {
			return err
		}
		c.send(proto.NewAck(m.ID))
	}
	reading, err := sysstat.Read(false)
	if err != nil {
		return err
	}
	list := proto.MachineTasksList{Type: "machine.tasks.list", Items: []proto.MachineTasks{}}
	for _, id := range c.machineIDs() {
		total := reading.Mem.Total
		if id != "" {
			total = 0
			if c.s.Hosts != nil {
				ctx, cancel := context.WithTimeout(c.ctx, 3*time.Second)
				reply, err := c.s.Hosts.Manager.Operation(ctx, id, ops.Msg{Op: "stats"})
				cancel()
				if err == nil && reply.Stats != nil {
					total = reply.Stats.Mem.Total
				}
			}
		}
		p, err := c.s.Tasks.Get(id, total)
		if err != nil {
			return err
		}
		list.Items = append(list.Items, p)
	}
	c.send(list)
	return nil
}

func (c *conn) tasksSnapshot() {
	if c.s.Tasks == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapShareWork) {
		return
	}
	_ = c.tasksVerb(proto.ClientMessage{Type: "machine.tasks.list"})
}
