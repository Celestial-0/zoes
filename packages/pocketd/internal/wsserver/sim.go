package wsserver

import (
	"fmt"
	"slices"

	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func (c *conn) simVerb(m proto.ClientMessage) error {
	if c.s.Sim == nil || !slices.Contains(c.caps, proto.CapSim) {
		return proto.ErrMalformed
	}
	c.send(proto.NewSimOpened(m.ID, fmt.Sprintf("http://127.0.0.1:%d%s", c.s.SimPort(), c.s.Sim.Path(c.who.Has(peer.Own)))))
	return nil
}
