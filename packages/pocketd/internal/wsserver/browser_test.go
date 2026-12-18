package wsserver

import (
	"context"
	"encoding/json"
	"net"
	"net/http"
	"slices"
	"testing"

	"pocketd/internal/browser"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func TestBrowserControlNegotiatesOnlyWithTheLocalOwner(t *testing.T) {
	for _, who := range []peer.Principal{peer.OwnerOf(1), peer.OwnerByToken("remote")} {
		var bridge browser.Bridge
		_, _, p := local(t, who, func(s *Server) { s.Browser = &bridge })
		p.send(`{"type":"hello","id":"h","clientId":"desktop","protocolVersion":3,"caps":["registry.v2","browser.v1"]}`)
		hello := p.recv()
		caps, _ := hello["caps"].([]any)
		if slices.Contains(caps, any(proto.CapBrowser)) != (who.Pid > 0) {
			t.Fatalf("caps: %v", hello)
		}
		if who.Pid <= 0 {
			continue
		}
		if p.recv()["type"] != "agent.list" {
			t.Fatal("missing agent list")
		}
		// A round trip ensures the hello handler has installed the route.
		p.send(`{"type":"agent.list","id":"list"}`)
		for p.recv()["type"] != "agent.list" {
		}
		done := make(chan string, 1)
		go func() {
			r, err := bridge.Call(t.Context(), "a1", "browser_snapshot", json.RawMessage("{}"))
			if err != nil {
				done <- err.Error()
				return
			}
			done <- string(r)
		}()
		req := p.recv()
		if req["type"] != "browser.request" || req["agentId"] != "a1" {
			t.Fatalf("request: %v", req)
		}
		// A repeated eligible hello must preserve the pending request's identity.
		p.send(`{"type":"hello","id":"repeat","clientId":"desktop","protocolVersion":3,"caps":["registry.v2","browser.v1"]}`)
		p.send(`{"type":"browser.result","id":` + q(req["id"].(string)) + `,"result":{"value":{"text":"Hello"}}}`)
		if got := <-done; got != `{"text":"Hello"}` {
			t.Fatalf("browser reply: %s", got)
		}
	}
}

func TestBrowserAcceptsTheWindowsDesktopTokenOnlyOnTheLocalSocket(t *testing.T) {
	local := context.WithValue(t.Context(), http.LocalAddrContextKey, &net.UnixAddr{Name: "pocketd.sock", Net: "unix"})
	remote := context.WithValue(t.Context(), http.LocalAddrContextKey, &net.TCPAddr{})
	desktop := peer.OwnerByToken("desktop")
	if !browserOwner(desktop, local) || browserOwner(desktop, remote) || browserOwner(peer.Principal{Kind: peer.PTY, Pid: 7}, local) {
		t.Fatal("browser must only be routed to the local owner")
	}
}
