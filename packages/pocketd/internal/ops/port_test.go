package ops

import (
	"bufio"
	"errors"
	"fmt"
	"io"
	"net"
	"testing"
	"time"

	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

type fakePorts []proto.Port

func (f fakePorts) Dialable(int) ([]proto.Port, error) { return f, nil }

func listing(addr string, ports ...int) []proto.Port {
	var out []proto.Port
	for _, p := range ports {
		out = append(out, proto.Port{Port: p, Address: addr})
	}
	return out
}

func tcpPort(t *testing.T, ln net.Listener) int {
	t.Helper()
	return ln.Addr().(*net.TCPAddr).Port
}

// upstream listens on addr and hands each conn to serve.
func upstream(t *testing.T, addr string, serve func(net.Conn)) net.Listener {
	t.Helper()
	ln, err := net.Listen("tcp", addr)
	if err != nil {
		t.Skipf("can't listen on %s: %v", addr, err)
	}
	t.Cleanup(func() { ln.Close() })
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go serve(c)
		}
	}()
	return ln
}

func echo(c net.Conn) {
	io.Copy(c, c)
	c.Close()
}

func portServer(ports fakePorts, own ...int) *Server {
	return &Server{Terminals: terminal.NewManager(), Ports: ports, Own: func() []int { return own }}
}

// after is what the server sends once its reply is read: the decoder may already hold some of it, behind the reply's newline.
func after(c *Conn) io.Reader {
	r := bufio.NewReader(io.MultiReader(c.dec.Buffered(), c.br))
	skipLine(r)
	return r
}

func wantError(t *testing.T, c *Conn, code string) {
	t.Helper()
	m, err := c.Recv()
	if err != nil || m.Ev != "error" || m.ErrorCode != code {
		t.Fatalf("got %+v %v, want an error with code %q", m, err, code)
	}
}

func dialPort(t *testing.T, c *Conn, port int) {
	t.Helper()
	if err := c.Send(Msg{Op: "port.dial", ID: "1", Port: port}); err != nil {
		t.Fatal(err)
	}
}

func wantOK(t *testing.T, c *Conn) {
	t.Helper()
	if m, err := c.Recv(); err != nil || m.Ev != "ok" || m.ID != "1" {
		t.Fatalf("got %+v %v, want ok", m, err)
	}
}

func readN(t *testing.T, r io.Reader, n int) string {
	t.Helper()
	buf := make([]byte, n)
	if _, err := io.ReadFull(r, buf); err != nil {
		t.Fatalf("read: %v (got %q)", err, buf)
	}
	return string(buf)
}

func TestAnOwnerDialsAListedPortAndBytesRoundTripIncludingThoseSentWithTheRequest(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port))))
	req := fmt.Sprintf(`{"op":"port.dial","id":"1","port":%d}`, port)
	if _, err := c.conn.Write([]byte(req + "\nhello")); err != nil {
		t.Fatal(err)
	}
	wantOK(t, c)
	raw := after(c)
	if got := readN(t, raw, 5); got != "hello" {
		t.Fatalf("got %q", got)
	}
	c.conn.Write([]byte("world"))
	if got := readN(t, raw, 5); got != "world" {
		t.Fatalf("got %q", got)
	}
}

func TestAHalfClosedTunnelStillDeliversTheReply(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", func(c net.Conn) {
		b, _ := io.ReadAll(c)
		c.Write([]byte("got:" + string(b)))
		c.Close()
	}))
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port))))
	dialPort(t, c, port)
	wantOK(t, c)
	c.conn.Write([]byte("ping"))
	c.conn.(interface{ CloseWrite() error }).CloseWrite()
	b, err := io.ReadAll(after(c))
	if err != nil || string(b) != "got:ping" {
		t.Fatalf("got %q %v", b, err)
	}
}

func TestAPortListedOnEveryIPv4AddressIsDialledOnLoopback(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	c := start(t, portServer(fakePorts(listing("0.0.0.0", port))))
	dialPort(t, c, port)
	wantOK(t, c)
}

func TestATerminalPeerCannotDialAPort(t *testing.T) {
	s := portServer(fakePorts{})
	who := peer.Principal{Kind: peer.PTY, Pid: 2, Terminal: "t1", Scopes: peer.PTYScopes}
	if r := s.check(who, Msg{Op: "port.dial", Port: 5173}); r == nil || r.Code != proto.CodeScopeDenied {
		t.Fatalf("got %+v", r)
	}
	if r := s.check(peer.Principal{Kind: peer.MCP}, Msg{Op: "port.dial", Port: 5173}); r == nil {
		t.Fatal("an MCP peer dialled a port")
	}
	if r := s.check(peer.OwnerOf(1), Msg{Op: "port.dial", Port: 5173}); r != nil {
		t.Fatalf("the owner was refused: %s", r.Message)
	}
}

func TestAPortNotListedAsTheUsersIsUnknownEvenWhenSomethingListensThere(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port+1))))
	dialPort(t, c, port)
	wantError(t, c, proto.CodePortUnknown)
	dialPort(t, c, 0)
	wantError(t, c, proto.CodePortUnknown)
	dialPort(t, c, 70000)
	wantError(t, c, proto.CodePortUnknown)
}

type failedScan struct{}

func (failedScan) Dialable(int) ([]proto.Port, error) { return nil, errors.New("no process table") }

func TestAPortIsRefusedWhenTheScanFails(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	s := portServer(nil)
	s.Ports = failedScan{}
	c := start(t, s)
	dialPort(t, c, port)
	wantError(t, c, "")
}

func TestAPortHeldOnAnotherAddressIsUnknown(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	c := start(t, portServer(fakePorts(listing("192.168.1.5", port))))
	dialPort(t, c, port)
	wantError(t, c, proto.CodePortUnknown)
}

func TestAListedPortWithNothingListeningIsUnknown(t *testing.T) {
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	port := tcpPort(t, ln)
	ln.Close()
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port))))
	dialPort(t, c, port)
	wantError(t, c, proto.CodePortUnknown)
}

func TestPocketdsOwnPortIsRefusedEvenWhenListed(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	listed := fakePorts(listing("127.0.0.1", port))
	c := start(t, portServer(listed, port))
	dialPort(t, c, port)
	wantError(t, c, proto.CodePortRefused)
}

func TestAServerWithoutPortsOrOwnRefusesEveryDial(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	listed := fakePorts(listing("127.0.0.1", port))
	for name, s := range map[string]*Server{
		"no ports": {Terminals: terminal.NewManager(), Own: func() []int { return nil }},
		"no own":   {Terminals: terminal.NewManager(), Ports: listed},
	} {
		c := start(t, s)
		dialPort(t, c, port)
		if m, err := c.Recv(); err != nil || m.Ev != "error" {
			t.Errorf("%s: got %+v %v", name, m, err)
		}
	}
}

func TestAPortOnlyIPv6ListensOnIsDialledOverIPv6(t *testing.T) {
	port := tcpPort(t, upstream(t, "[::1]:0", echo))
	c := start(t, portServer(fakePorts(listing("::1", port))))
	dialPort(t, c, port)
	wantOK(t, c)
	c.conn.Write([]byte("v6"))
	if got := readN(t, after(c), 2); got != "v6" {
		t.Fatalf("got %q", got)
	}
}

func TestAPortListedOnIPv6IsNeverDialledOnIPv4(t *testing.T) {
	v4 := upstream(t, "127.0.0.1:0", func(c net.Conn) { c.Write([]byte("v4")); c.Close() })
	port := tcpPort(t, v4)
	upstream(t, fmt.Sprintf("[::1]:%d", port), func(c net.Conn) { c.Write([]byte("v6")); c.Close() })
	c := start(t, portServer(fakePorts(listing("::1", port))))
	dialPort(t, c, port)
	wantOK(t, c)
	if got := readN(t, after(c), 2); got != "v6" {
		t.Fatalf("got %q", got)
	}
}

func TestTunnelsPastTheCapAreBusyUntilOneCloses(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", echo))
	srv := portServer(fakePorts(listing("127.0.0.1", port)))
	path := serve(t, srv)
	token := ownerToken(t, srv)
	var open []*Conn
	for range maxTunnels {
		c := dialOwner(t, path, token)
		dialPort(t, c, port)
		wantOK(t, c)
		open = append(open, c)
	}
	extra := dialOwner(t, path, token)
	dialPort(t, extra, port)
	wantError(t, extra, proto.CodePortBusy)
	open[0].Close()
	eventually(t, "the slot never came back", func() bool { return srv.tunnels.Load() < maxTunnels })
	dialPort(t, extra, port)
	wantOK(t, extra)
}

func TestAnUpstreamThatClosesClosesTheConn(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", func(c net.Conn) {
		c.Write([]byte("bye"))
		c.Close()
	}))
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port))))
	dialPort(t, c, port)
	wantOK(t, c)
	b, err := io.ReadAll(after(c))
	if err != nil || string(b) != "bye" {
		t.Fatalf("got %q %v", b, err)
	}
	c.conn.Write([]byte("x"))
	c.conn.Close()
}

func TestAnUpstreamThatResetsClosesTheConn(t *testing.T) {
	port := tcpPort(t, upstream(t, "127.0.0.1:0", func(c net.Conn) {
		// A reset before the dial returns fails the dial on macOS, so it waits for a byte through the tunnel.
		c.Read(make([]byte, 1))
		c.(*net.TCPConn).SetLinger(0)
		c.Close()
	}))
	c := start(t, portServer(fakePorts(listing("127.0.0.1", port))))
	dialPort(t, c, port)
	wantOK(t, c)
	c.conn.Write([]byte("x"))
	done := make(chan struct{})
	go func() {
		io.Copy(io.Discard, after(c))
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(5 * time.Second):
		t.Fatal("the conn stayed open")
	}
}

func eventually(t *testing.T, what string, ok func() bool) {
	t.Helper()
	for deadline := time.Now().Add(5 * time.Second); !ok(); time.Sleep(5 * time.Millisecond) {
		if time.Now().After(deadline) {
			t.Fatal(what)
		}
	}
}

func TestAmbiguousPortDoesNotSelectAnotherTerminalsListener(t *testing.T) {
	ports := []proto.Port{
		{Pid: 100, Address: "::1", Port: 4321},
		{Pid: 200, Address: "127.0.0.1", Port: 4321},
	}
	if got := targets(ports, 4321); len(got) != 0 {
		t.Fatalf("ambiguous port offered %v", got)
	}
	ports[1].Pid = 100
	if got := targets(ports, 4321); len(got) != 2 {
		t.Fatalf("one dual-stack service offered %v", got)
	}
}
