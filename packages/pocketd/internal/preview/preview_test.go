//go:build linux || darwin

package preview

import (
	"bufio"
	"context"
	"encoding/json"
	"io"
	"net"
	"os"
	"path/filepath"
	"strconv"
	"sync"
	"testing"
	"time"
)

// fakeHost is a pocketd that answers port.dial on a unix socket: ok then an echo for the ports in open, else an
// error. asked has each port it was asked for.
type fakeHost struct {
	path  string
	open  map[int]bool
	mu    sync.Mutex
	asked []int
}

func newFakeHost(t *testing.T, open ...int) *fakeHost {
	t.Helper()
	// t.TempDir is past a unix socket path's limit on macOS.
	dir, err := os.MkdirTemp("/tmp", "pv")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.RemoveAll(dir) })
	h := &fakeHost{path: filepath.Join(dir, "h.sock"), open: map[int]bool{}}
	for _, p := range open {
		h.open[p] = true
	}
	ln, err := net.Listen("unix", h.path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { ln.Close() })
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go h.serve(c)
		}
	}()
	return h
}

func (h *fakeHost) serve(c net.Conn) {
	defer c.Close()
	r := bufio.NewReader(c)
	line, err := r.ReadBytes('\n')
	if err != nil {
		return
	}
	var m struct {
		Op   string `json:"op"`
		ID   string `json:"id"`
		Port int    `json:"port"`
	}
	if json.Unmarshal(line, &m) != nil || m.Op != "port.dial" || m.ID != "1" {
		return
	}
	h.mu.Lock()
	h.asked = append(h.asked, m.Port)
	h.mu.Unlock()
	if !h.open[m.Port] {
		c.Write([]byte(`{"ev":"error","id":"1","errorCode":"port_unknown"}` + "\n"))
		return
	}
	// Bytes behind the reply must reach the client too.
	c.Write([]byte(`{"ev":"ok","id":"1"}` + "\nhi:"))
	io.Copy(c, r)
}

func (h *fakeHost) dial() (net.Conn, error) { return net.Dial("unix", h.path) }

func (h *fakeHost) askedPorts() []int {
	h.mu.Lock()
	defer h.mu.Unlock()
	return append([]int(nil), h.asked...)
}

func proxy(t *testing.T, h *fakeHost, allowed func(net.Conn) bool) (int, context.CancelFunc) {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(cancel)
	port, err := serve(ctx, h.dial, allowed)
	if err != nil {
		t.Fatal(err)
	}
	return port, cancel
}

func anyone(net.Conn) bool { return true }

func connect(t *testing.T, proxyPort int) (net.Conn, *bufio.Reader) {
	t.Helper()
	c, err := net.Dial("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(proxyPort)))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	c.SetDeadline(time.Now().Add(5 * time.Second))
	return c, bufio.NewReader(c)
}

func greet(t *testing.T, c net.Conn, r *bufio.Reader, methods ...byte) []byte {
	t.Helper()
	c.Write(append([]byte{5, byte(len(methods))}, methods...))
	got := make([]byte, 2)
	if _, err := io.ReadFull(r, got); err != nil {
		t.Fatalf("greeting reply: %v", err)
	}
	return got
}

func request(t *testing.T, c net.Conn, r *bufio.Reader, cmd byte, addr []byte, port uint16) byte {
	t.Helper()
	c.Write(append(append([]byte{5, cmd, 0}, addr...), byte(port>>8), byte(port)))
	got := make([]byte, 10)
	if _, err := io.ReadFull(r, got); err != nil {
		t.Fatalf("request reply: %v", err)
	}
	return got[1]
}

func domain(name string) []byte { return append([]byte{3, byte(len(name))}, name...) }

func TestAConnectToLocalhostReachesTheHostsPortDial(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, _ := proxy(t, h, anyone)
	c, r := connect(t, p)
	if m := greet(t, c, r, 0); m[0] != 5 || m[1] != 0 {
		t.Fatalf("method reply %v", m)
	}
	if code := request(t, c, r, 1, domain("localhost"), 5173); code != 0 {
		t.Fatalf("reply %d", code)
	}
	c.Write([]byte("ping"))
	got := make([]byte, len("hi:ping"))
	if _, err := io.ReadFull(r, got); err != nil || string(got) != "hi:ping" {
		t.Fatalf("got %q %v", got, err)
	}
	if asked := h.askedPorts(); len(asked) != 1 || asked[0] != 5173 {
		t.Fatalf("host asked for %v", asked)
	}
}

func TestEveryLoopbackFormOfATargetReachesThePort(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, _ := proxy(t, h, anyone)
	for name, addr := range map[string][]byte{
		"a name under localhost": domain("App.Localhost"),
		"upper-case localhost":   domain("LOCALHOST"),
		"127.0.0.1":              {1, 127, 0, 0, 1},
		"127.9.9.9":              {1, 127, 9, 9, 9},
		"::1":                    append([]byte{4}, net.IPv6loopback...),
	} {
		c, r := connect(t, p)
		greet(t, c, r, 0)
		if code := request(t, c, r, 1, addr, 5173); code != 0 {
			t.Errorf("%s: reply %d", name, code)
		}
	}
}

func TestATargetOffLoopbackOrACommandButConnectIsRefusedBeforeTheHostIsAsked(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, _ := proxy(t, h, anyone)
	for name, c := range map[string]struct {
		cmd  byte
		addr []byte
		want byte
	}{
		"example.com":        {1, domain("example.com"), 0x02},
		"notlocalhost":       {1, domain("notlocalhost"), 0x02},
		"localhost.example":  {1, domain("localhost.example"), 0x02},
		"10.0.0.1":           {1, []byte{1, 10, 0, 0, 1}, 0x02},
		"0.0.0.0":            {1, []byte{1, 0, 0, 0, 0}, 0x02},
		"an IPv4-mapped ::1": {1, append([]byte{4}, net.ParseIP("::ffff:127.0.0.1")...), 0x02},
		"2001:db8::1":        {1, append([]byte{4}, net.ParseIP("2001:db8::1")...), 0x02},
		"BIND to localhost":  {2, domain("localhost"), 0x07},
		"UDP to localhost":   {3, domain("localhost"), 0x07},
		"an unknown type":    {1, []byte{9, 0, 0, 0, 0}, 0x08},
	} {
		conn, r := connect(t, p)
		greet(t, conn, r, 0)
		if c.want == 0x08 {
			conn.Write(append([]byte{5, c.cmd, 0}, c.addr...))
			got := make([]byte, 10)
			if _, err := io.ReadFull(r, got); err != nil || got[1] != c.want {
				t.Errorf("%s: got %v %v", name, got, err)
			}
			continue
		}
		if code := request(t, conn, r, c.cmd, c.addr, 5173); code != c.want {
			t.Errorf("%s: reply %d, want %d", name, code, c.want)
		}
	}
	if asked := h.askedPorts(); len(asked) != 0 {
		t.Fatalf("host was asked for %v", asked)
	}
}

func TestAClientWithoutTheNoAuthMethodIsTurnedAway(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, _ := proxy(t, h, anyone)
	c, r := connect(t, p)
	if m := greet(t, c, r, 2); m[1] != 0xFF {
		t.Fatalf("method reply %v", m)
	}
	if _, err := r.ReadByte(); err == nil {
		t.Fatal("the conn stayed open")
	}
}

func TestAPortTheHostRefusesIsRefusedToTheClient(t *testing.T) {
	h := newFakeHost(t)
	p, _ := proxy(t, h, anyone)
	c, r := connect(t, p)
	greet(t, c, r, 0)
	if code := request(t, c, r, 1, domain("localhost"), 6379); code != 0x05 {
		t.Fatalf("reply %d", code)
	}
}

func TestAConnFromAnotherUserIsClosedBeforeAByteIsRead(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, _ := proxy(t, h, func(net.Conn) bool { return false })
	c, r := connect(t, p)
	c.Write([]byte{5, 1, 0})
	if b, err := r.ReadByte(); err == nil {
		t.Fatalf("the proxy answered %d", b)
	}
	if asked := h.askedPorts(); len(asked) != 0 {
		t.Fatalf("host was asked for %v", asked)
	}
}

func TestThisProcessesOwnConnPassesTheUIDCheck(t *testing.T) {
	ln, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	accepted := make(chan net.Conn, 1)
	go func() {
		c, _ := ln.Accept()
		accepted <- c
	}()
	client, err := net.Dial("tcp4", ln.Addr().String())
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	server := <-accepted
	defer server.Close()
	if !sameUser(server) {
		t.Error("this user's own conn was refused")
	}
}

func TestTheListenerAndItsConnsCloseWhenTheContextEnds(t *testing.T) {
	h := newFakeHost(t, 5173)
	p, cancel := proxy(t, h, anyone)
	c, r := connect(t, p)
	greet(t, c, r, 0)
	if code := request(t, c, r, 1, domain("localhost"), 5173); code != 0 {
		t.Fatalf("reply %d", code)
	}
	cancel()
	if _, err := io.ReadAll(r); err != nil {
		t.Fatalf("the open tunnel didn't close: %v", err)
	}
	deadline := time.Now().Add(5 * time.Second)
	for {
		l, err := net.Dial("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(p)))
		if err != nil {
			return
		}
		l.Close()
		if time.Now().After(deadline) {
			t.Fatal("the listener is still open")
		}
		time.Sleep(10 * time.Millisecond)
	}
}
