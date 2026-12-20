package ops

import (
	"bufio"
	"io"
	"net"
	"net/http"
	"testing"

	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

func TestADevicesConnSpeaksHTTPOnceItIsGivenUp(t *testing.T) {
	s := &Server{Terminals: terminal.NewManager(), SimTunnel: func(c net.Conn) {
		defer c.Close()
		r, err := http.ReadRequest(bufio.NewReader(c))
		if err != nil {
			return
		}
		io.WriteString(c, "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n"+r.URL.Path)
	}}
	c := start(t, s)
	// The request follows its sim.dial without waiting, so some of it is read along with that.
	if err := c.Send(Msg{Op: "sim.dial", ID: "1"}); err != nil {
		t.Fatal(err)
	}
	io.WriteString(c.conn, "GET /api/device HTTP/1.1\r\nHost: devices\r\n\r\n")
	wantOK(t, c)
	res, err := http.ReadResponse(bufio.NewReader(after(c)), nil)
	if err != nil {
		t.Fatal(err)
	}
	if b, _ := io.ReadAll(res.Body); string(b) != "/api/device" {
		t.Fatalf("%s", b)
	}
}

func TestAnAgentsTerminalReachesNoDevicesPastItsTools(t *testing.T) {
	who := peer.Principal{Kind: peer.PTY, Pid: 2, Terminal: "t1", Scopes: peer.PTYScopes}
	if r := (&Server{Terminals: terminal.NewManager()}).check(who, Msg{Op: "sim.dial"}); r == nil || r.Code != proto.CodeScopeDenied {
		t.Fatalf("%+v", r)
	}
}
