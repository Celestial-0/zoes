//go:build linux || darwin

package e2e

import (
	"bufio"
	"crypto/ed25519"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"net/http"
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

func TestAHostsOwnServersOpenThroughItsPreviewProxyAndNothingElseDoes(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("needs python3 for a dev server")
	}
	host := Start(t, asHost)
	mac := Start(t, fakeSSH)
	reach(t, mac, host)

	dev := freePort(t)
	host.Spawn("python3", "-m", "http.server", strconv.Itoa(dev), "--bind", "127.0.0.1")
	// An agent keeps its Terminal while the shell that started the server exits.
	adopted := freePort(t)
	host.Spawn("sh", "-c", `sh -c 'python3 -m http.server "$0" --bind 127.0.0.1 &' "$0"; sleep 60`, strconv.Itoa(adopted))
	outside := freePort(t)
	server := exec.Command("python3", "-m", "http.server", strconv.Itoa(outside), "--bind", "127.0.0.1")
	if err := server.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { server.Process.Kill(); server.Wait() }()
	closed := freePort(t)

	owner := mac.Owner(proto.CapHosts)
	addDevbox(owner)
	var preview int
	var key *[32]byte
	owner.WaitFor("devbox online with a preview port", func(m Message) bool {
		h, ok := shown(m, "devbox")
		preview, key = h.Preview, h.PreviewKey
		return ok && h.Link.State == proto.LinkOnline && h.Preview != 0
	})

	for _, port := range []int{dev, adopted, outside} {
		var page string
		host.eventually(fmt.Sprintf("server on %d to answer through the proxy", port), func() bool {
			c, code := connect(t, preview, "localhost", port)
			if code != 0 {
				return false
			}
			fmt.Fprintf(c, "GET / HTTP/1.0\r\nHost: localhost:%d\r\n\r\n", port)
			page, _ = bufio.NewReader(c).ReadString('\n')
			return strings.HasPrefix(page, "HTTP/1.0 200")
		})
		t.Logf("through the proxy on :%d, localhost:%d said %q", preview, port, strings.TrimSpace(page))
	}

	lease, err := net.DialTimeout("tcp4", fmt.Sprintf("127.0.0.1:%d", preview), 5*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	defer lease.Close()
	lease.SetDeadline(time.Now().Add(10 * time.Second))
	req := append(binary.BigEndian.AppendUint16([]byte("ZPF2"), uint16(adopted)), make([]byte, 16)...)
	if _, err := lease.Write(req); err != nil {
		t.Fatal(err)
	}
	var local uint16
	if err := binary.Read(lease, binary.BigEndian, &local); err != nil {
		t.Fatal(err)
	}
	var sig [64]byte
	if _, err := io.ReadFull(lease, sig[:]); err != nil || key == nil || !ed25519.Verify(key[:], binary.BigEndian.AppendUint16(req, local), sig[:]) {
		t.Fatalf("unverified preview lease: %v", err)
	}

	client := http.Client{Timeout: 10 * time.Second}
	resp, err := client.Get(fmt.Sprintf("http://127.0.0.1:%d/", local))
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("through the forward: %s", resp.Status)
	}
	t.Logf("through the forward on :%d, localhost:%d said %q", local, adopted, resp.Status)

	if _, code := connect(t, preview, "localhost", closed); code != 5 {
		t.Fatalf("a port nothing listens on answered %d, want refused", code)
	}
	refused, err := net.DialTimeout("tcp4", fmt.Sprintf("127.0.0.1:%d", preview), 5*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	defer refused.Close()
	refused.SetDeadline(time.Now().Add(10 * time.Second))
	req = append(binary.BigEndian.AppendUint16([]byte("ZPF2"), uint16(closed)), make([]byte, 16)...)
	if _, err := refused.Write(req); err != nil {
		t.Fatal(err)
	}
	answer, err := io.ReadAll(refused)
	if err != nil || len(answer) < 66 || binary.BigEndian.Uint16(answer) != 0 ||
		!ed25519.Verify(key[:], append(req, answer[:2]...), answer[2:66]) || string(answer[66:]) != "Nothing of yours listens on that port" {
		t.Fatalf("a lease for a closed port answered %q, %v", answer, err)
	}
	if _, code := connect(t, preview, "example.com", 80); code != 2 {
		t.Fatalf("a host that isn't loopback answered %d, want not allowed", code)
	}
}
