package ops

import (
	"bufio"
	"encoding/json"
	"io"
	"net"

	"pocketd/internal/proto"
)

// simDial answers a sim.dial, and reports whether c was given to SimTunnel, which speaks HTTP on it until either side
// ends; c is closed by then. On false the conn goes on as JSON.
func (s *Server) simDial(c *Conn, m Msg) bool {
	if s.SimTunnel == nil {
		c.Send(Msg{Ev: "error", ID: m.ID, Error: "sim.dial unsupported"})
		return false
	}
	if s.tunnels.Add(1) > maxTunnels {
		s.tunnels.Add(-1)
		c.Send(Msg{Ev: "error", ID: m.ID, Error: "Too many tunnels are open", ErrorCode: proto.CodePortBusy})
		return false
	}
	defer s.tunnels.Add(-1)
	defer c.Close()
	c.mu.Lock()
	// Replies still owed to earlier ops on this conn must not land in the stream.
	c.enc = json.NewEncoder(io.Discard)
	c.mu.Unlock()
	if err := json.NewEncoder(c.conn).Encode(Msg{Ev: "ok", ID: m.ID}); err != nil {
		return true
	}
	// The decoder stopped at the request's `}`, leaving its newline at the head of what it buffered.
	rest := bufio.NewReader(io.MultiReader(c.dec.Buffered(), c.br))
	skipLine(rest)
	s.SimTunnel(&rawConn{c.conn, rest})
	return true
}

// rawConn reads what the JSON decoder had read ahead before the conn's own bytes.
type rawConn struct {
	net.Conn
	r io.Reader
}

func (c *rawConn) Read(b []byte) (int, error) { return c.r.Read(b) }
