package wsserver

import (
	"path/filepath"
	"testing"

	"pocketd/internal/hostlink"
	"pocketd/internal/peer"
	"pocketd/internal/statedb/dbtest"
)

func TestDirectLinkFramesNeedAnOwnerAndTheHostLinksCapability(t *testing.T) {
	for _, kind := range []string{"owner", "old owner"} {
		t.Run(kind, func(t *testing.T) {
			who := peer.OwnerOf(1)
			_, _, p := local(t, who, func(s *Server) {
				s.HostLinks = hostlink.New(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), t.TempDir(), t.TempDir())
			})
			defer p.ws.CloseNow()
			caps := `["host-links.v1"]`
			if kind == "old owner" {
				caps = `[]`
			}
			p.send(`{"type":"hello","id":"h","clientId":"test","protocolVersion":3,"caps":` + caps + `}`)
			p.recv()
			p.recv()
			if kind == "owner" {
				if m := p.recv(); m["type"] != "host.links.list" {
					t.Fatal(m)
				}
			}
			p.send(`{"type":"host.links.set","id":"s","sourceId":"vps","targetId":"build-box","enabled":true}`)
			if m := p.recv(); m["type"] != "error" {
				t.Fatal(m)
			}
		})
	}
	for _, verb := range []string{"ws:host.links.list", "ws:host.links.set", "ws:host.links.configure", "ops:link.task"} {
		for _, who := range []peer.Principal{{Kind: peer.Device, Scopes: []peer.Scope{peer.Observe, peer.Drive, peer.Spawn}}, peer.Delegated("agent"), {Kind: peer.PTY, Scopes: peer.PTYScopes}} {
			if who.Check(verb, "", "") == nil {
				t.Fatalf("%s accepted %s", verb, who.Kind)
			}
		}
	}
}

func TestOnlyTheMacsHostConnectionCanConfigureLinkKeys(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		s.HostLinks = hostlink.New(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), t.TempDir(), t.TempDir())
	})
	defer p.ws.CloseNow()
	p.send(`{"type":"hello","id":"h","clientId":"desktop","protocolVersion":3,"caps":["host-links.v1","registry.v2"]}`)
	p.recv()
	p.recv()
	p.recv()
	p.send(`{"type":"host.links.configure","id":"k","config":{"action":"key","id":"link-one","sourceId":"vps","targetId":"build-box"}}`)
	if m := p.recv(); m["type"] != "error" {
		t.Fatal(m)
	}
}
