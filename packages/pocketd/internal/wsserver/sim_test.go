package wsserver

import (
	"context"
	"crypto/tls"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"

	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/sim"
)

func withSim(s *Server) {
	s.Sim, s.SimPort = sim.New(os.TempDir(), os.Environ), func() int { return 4618 }
}

func TestSimOpenHandsADriverThePagesLoopbackAddress(t *testing.T) {
	_, _, p := local(t, peer.Principal{Kind: peer.Device, Scopes: []peer.Scope{peer.Observe, peer.Drive}}, withSim)
	helloWith(p, proto.CapSim)
	p.send(`{"type":"sim.open","id":"sim-1"}`)
	m := p.recv()
	url, _ := m["url"].(string)
	if m["type"] != "sim.opened" || m["id"] != "sim-1" || !strings.HasPrefix(url, "http://127.0.0.1:4618/sim/") || !strings.HasSuffix(url, "/") {
		t.Fatalf("%v", m)
	}
}

func TestSimOpenIsRefusedToAWatcherAndToATerminalsProcess(t *testing.T) {
	for _, who := range []peer.Principal{
		{Kind: peer.Device, Scopes: []peer.Scope{peer.Observe}},
		{Kind: peer.PTY, Terminal: "t1", Scopes: peer.PTYScopes},
	} {
		_, _, p := local(t, who, withSim)
		helloWith(p, proto.CapSim)
		p.send(`{"type":"sim.open","id":"sim-1"}`)
		if m := p.recv(); m["type"] != "error" || m["code"] != proto.CodeScopeDenied {
			t.Errorf("%v: %v", who.Kind, m)
		}
	}
}

func TestSimOpenWithoutItsCapIsMalformed(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), withSim)
	helloWith(p)
	p.send(`{"type":"sim.open","id":"sim-1"}`)
	if m := p.recv(); m["type"] != "error" || m["message"] != "Malformed message" {
		t.Fatalf("%v", m)
	}
}

func TestSimOpenWhereNoSimulatorIsServedIsMalformed(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1))
	helloWith(p, proto.CapSim)
	p.send(`{"type":"sim.open","id":"sim-1"}`)
	if m := p.recv(); m["type"] != "error" || m["message"] != "Malformed message" {
		t.Fatalf("%v", m)
	}
}

func TestTheSimulatorPageIsServedOnlyOverPlainHTTPNeverOnTheTLSListeners(t *testing.T) {
	s := &Server{}
	withSim(s)
	plain := httptest.NewRequest(http.MethodGet, s.Sim.Path(false), nil)
	w := httptest.NewRecorder()
	s.ServeHTTP(w, plain)
	if w.Code != http.StatusOK {
		t.Fatalf("plain http: %d", w.Code)
	}
	overTLS := httptest.NewRequest(http.MethodGet, s.Sim.Path(false), nil)
	overTLS.TLS = &tls.ConnectionState{}
	w = httptest.NewRecorder()
	s.ServeHTTP(w, overTLS)
	if w.Code == http.StatusOK {
		t.Fatal("served the Simulator over a TLS listener")
	}
}

// Against a booted device: ZOES_DEVICE_ID=<udid or serial> go test ./internal/wsserver -run Streams.
func TestABootedDeviceStreamsThroughTheServersOwnHandler(t *testing.T) {
	id := os.Getenv("ZOES_DEVICE_ID")
	if id == "" {
		t.Skip("set ZOES_DEVICE_ID to a booted device")
	}
	s := &Server{}
	s.Sim = sim.New(t.TempDir(), os.Environ)
	t.Cleanup(func() { s.Sim.Close() })
	srv := httptest.NewServer(s)
	t.Cleanup(srv.Close)
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	c, _, err := websocket.Dial(ctx, "ws"+strings.TrimPrefix(srv.URL, "http")+s.Sim.Path(false)+"api/devices/"+id+"/stream", nil)
	if err != nil {
		t.Fatal(err)
	}
	defer c.CloseNow()
	c.SetReadLimit(8 << 20)
	var config bool
	for frames := 0; frames < 30; {
		kind, data, err := c.Read(ctx)
		if err != nil {
			t.Fatalf("after %d frames: %v", frames, err)
		}
		switch {
		case kind == websocket.MessageText && strings.Contains(string(data), `"config"`):
			config = true
		case kind == websocket.MessageBinary && len(data) > 5:
			if !config {
				t.Fatal("a frame came before the decoder's config")
			}
			frames++
			// The stream holds back frames the client hasn't acked.
			seq := uint32(data[1])<<24 | uint32(data[2])<<16 | uint32(data[3])<<8 | uint32(data[4])
			if err := c.Write(ctx, websocket.MessageText, []byte(fmt.Sprintf(`{"type":"ack","seq":%d}`, seq))); err != nil {
				t.Fatal(err)
			}
		}
	}
	shotCtx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(shotCtx, http.MethodPost, srv.URL+s.Sim.Path(false)+"api/devices/"+id+"/screenshot", nil)
	if err != nil {
		t.Fatal(err)
	}
	res, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer res.Body.Close()
	var shot struct{ Path string }
	if err := json.NewDecoder(res.Body).Decode(&shot); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(shot.Path); err != nil {
		t.Fatalf("screenshot for the chat: %v", err)
	}
}
