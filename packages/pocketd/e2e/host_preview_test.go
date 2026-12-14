//go:build linux || darwin

package e2e

import (
	"bufio"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"os/exec"
	"strconv"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
)

// connect asks the SOCKS5 proxy on port to reach host:to, and returns the conn and the proxy's reply code.
func connect(t *testing.T, port int, host string, to int) (net.Conn, byte) {
	t.Helper()
	c, err := net.DialTimeout("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(port)), 5*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	c.SetDeadline(time.Now().Add(10 * time.Second))
	req := []byte{5, 1, 0, 5, 1, 0, 3, byte(len(host))}
	req = binary.BigEndian.AppendUint16(append(req, host...), uint16(to))
	if _, err := c.Write(req); err != nil {
		t.Fatal(err)
	}
	reply := make([]byte, 12)
	if _, err := io.ReadFull(c, reply[:2]); err != nil || reply[1] != 0 {
		t.Fatalf("greeting %v %v", reply[:2], err)
	}
	if _, err := io.ReadFull(c, reply[2:4]); err != nil {
		t.Fatalf("no reply: %v", err)
	}
	if reply[3] == 0 {
		io.ReadFull(c, reply[4:12])
	}
	return c, reply[3]
}

func TestAHostsTerminalServerOpensThroughItsPreviewProxyAndNothingElseDoes(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("needs python3 for a dev server")
	}
	host := Start(t, asHost)
	mac := Start(t, fakeSSH)
	reach(t, mac, host)

	dev := freePort(t)
	host.Spawn("python3", "-m", "http.server", strconv.Itoa(dev), "--bind", "127.0.0.1")
	other, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer other.Close()

	owner := mac.Owner(proto.CapHosts)
	addDevbox(owner)
	var preview int
	owner.WaitFor("devbox online with a preview port", func(m Message) bool {
		h, ok := shown(m, "devbox")
		preview = h.Preview
		return ok && h.Link.State == proto.LinkOnline && h.Preview != 0
	})

	var page string
	host.eventually("the Terminal's server to answer through the proxy", func() bool {
		c, code := connect(t, preview, "localhost", dev)
		if code != 0 {
			return false
		}
		fmt.Fprintf(c, "GET / HTTP/1.0\r\nHost: localhost:%d\r\n\r\n", dev)
		line, _ := bufio.NewReader(c).ReadString('\n')
		page = line
		return strings.HasPrefix(line, "HTTP/1.0 200")
	})

	if _, code := connect(t, preview, "localhost", other.Addr().(*net.TCPAddr).Port); code != 5 {
		t.Fatalf("a port no Terminal listens on answered %d, want refused", code)
	}
	if _, code := connect(t, preview, "example.com", 80); code != 2 {
		t.Fatalf("a host that isn't loopback answered %d, want not allowed", code)
	}
	t.Logf("through the proxy on :%d, localhost:%d said %q", preview, dev, strings.TrimSpace(page))
}
