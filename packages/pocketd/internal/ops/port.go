package ops

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/netip"
	"slices"
	"strconv"
	"time"

	"pocketd/internal/proto"
)

const (
	maxTunnels  = 64
	dialTimeout = 5 * time.Second
)

// portDial answers a port.dial, and reports whether c became a raw pipe to the port, which it stays until either side
// ends; c is closed by then. On false the conn goes on as JSON.
func (s *Server) portDial(c *Conn, m Msg) bool {
	fail := func(code, text string) bool {
		c.Send(Msg{Ev: "error", ID: m.ID, Error: text, ErrorCode: code})
		return false
	}
	if s.Ports == nil || s.Own == nil {
		return fail("", "port.dial unsupported")
	}
	if m.Port < 1 || m.Port > 65535 {
		return fail(proto.CodePortUnknown, "No such port")
	}
	if slices.Contains(s.Own(), m.Port) {
		return fail(proto.CodePortRefused, "That port is pocketd's own")
	}
	// A fresh scan: the Monitor's last one may predate another program taking the port a Terminal let go.
	ports, err := s.Ports.Fresh()
	if err != nil {
		return fail("", "Couldn't read what listens here: "+err.Error())
	}
	at := targets(ports, m.Port)
	if len(at) == 0 {
		return fail(proto.CodePortUnknown, "Nothing a Terminal started listens on that port")
	}
	if s.tunnels.Add(1) > maxTunnels {
		s.tunnels.Add(-1)
		return fail(proto.CodePortBusy, "Too many tunnels are open")
	}
	defer s.tunnels.Add(-1)
	up, err := dialFirst(at, m.Port)
	if err != nil {
		return fail(proto.CodePortUnknown, "Nothing listens on that port")
	}
	defer up.Close()
	c.mu.Lock()
	// Replies still owed to earlier ops on this conn must not land in the stream.
	c.enc = json.NewEncoder(io.Discard)
	c.mu.Unlock()
	if err := json.NewEncoder(c.conn).Encode(Msg{Ev: "ok", ID: m.ID}); err != nil {
		c.Close()
		return true
	}
	pipe(c, up)
	return true
}

// targets is the loopback addresses that reach a listener on port in ports. Only the listener's own family counts: a
// Terminal's server on ::1 doesn't open 127.0.0.1, where another program may hold the same port.
func targets(ports []proto.Port, port int) []string {
	var out []string
	var pid int
	for _, p := range ports {
		a, err := netip.ParseAddr(p.Address)
		if err != nil || p.Port != port {
			continue
		}
		switch a = a.Unmap(); {
		case a.IsLoopback():
			out = append(out, a.String())
		case a.IsUnspecified() && a.Is4():
			out = append(out, "127.0.0.1")
		case a.IsUnspecified():
			out = append(out, "::1")
		default:
			continue
		}
		// port.dial names only a port. Never pick between different listeners
		// by address sort order when multiple processes share that number.
		if len(out) > 1 && pid != p.Pid {
			return nil
		}
		pid = p.Pid
	}
	slices.Sort(out)
	return slices.Compact(out)
}

func dialFirst(hosts []string, port int) (net.Conn, error) {
	ctx, cancel := context.WithTimeout(context.Background(), dialTimeout)
	defer cancel()
	var d net.Dialer
	var err error
	for _, host := range hosts {
		var up net.Conn
		if up, err = d.DialContext(ctx, "tcp", net.JoinHostPort(host, strconv.Itoa(port))); err == nil {
			return up, nil
		}
	}
	return nil, err
}

// pipe copies both ways until each side has ended, then closes c. One side ending in error closes both.
func pipe(c *Conn, up net.Conn) {
	defer c.Close()
	done := make(chan struct{}, 2)
	copyTo := func(dst net.Conn, src io.Reader) {
		if _, err := io.Copy(dst, src); err != nil {
			c.Close()
			up.Close()
		} else {
			closeWrite(dst)
		}
		done <- struct{}{}
	}
	go func() {
		// The decoder stopped at the request's `}`, leaving its newline at the head of what it buffered.
		rest := bufio.NewReader(io.MultiReader(c.dec.Buffered(), c.br))
		skipLine(rest)
		copyTo(up, rest)
	}()
	go copyTo(c.conn, up)
	<-done
	<-done
}

// skipLine drops the blanks up to the newline that ends a request.
func skipLine(r *bufio.Reader) {
	for {
		b, err := r.ReadByte()
		switch {
		case err != nil:
			return
		case b == '\n':
			return
		case b != ' ' && b != '\t' && b != '\r':
			r.UnreadByte()
			return
		}
	}
}

func closeWrite(c net.Conn) error {
	if w, ok := c.(interface{ CloseWrite() error }); ok {
		return w.CloseWrite()
	}
	return errors.New("no half-close")
}
