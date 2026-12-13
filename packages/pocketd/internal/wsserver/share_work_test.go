package wsserver

import (
	"os"
	"path/filepath"
	"pocketd/internal/hosts"
	"pocketd/internal/peer"
	"pocketd/internal/sharework"
	"pocketd/internal/statedb/dbtest"
	"testing"
)

func TestTaskSettingsRequireTheSharingCapability(t *testing.T) {
	for _, capable := range []bool{false, true} {
		_, _, p := local(t, peer.OwnerOf(1), func(s *Server) { s.Tasks = sharework.New(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))) })
		defer p.ws.CloseNow()
		caps := "[]"
		if capable {
			caps = `["share-work.v1"]`
		}
		p.send(`{"type":"hello","id":"h","clientId":"test","protocolVersion":3,"caps":` + caps + `}`)
		p.recv()
		p.recv()
		if capable {
			if m := p.recv(); m["type"] != "machine.tasks.list" {
				t.Fatal(m)
			}
		}
		p.send(`{"type":"machine.tasks.set","id":"s","settings":{"machineId":"","limit":3,"throughMac":false}}`)
		first := p.recv()
		if !capable {
			if first["type"] != "error" {
				t.Fatal(first)
			}
			continue
		}
		for first["type"] != "ack" {
			if first["type"] != "machine.tasks.list" {
				t.Fatal(first)
			}
			first = p.recv()
		}
	}
}

func TestLinkingAMachinePublishesItsTaskSettingsWithoutReconnecting(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	manager, err := hosts.Open(db, hosts.Paths{Home: t.TempDir()}, os.Environ, "1.0.0", "Mac")
	if err != nil {
		t.Fatal(err)
	}
	hs := &Hosts{Manager: manager}
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		s.Tasks = sharework.New(db)
		s.Hosts = hs
	})
	defer p.ws.CloseNow()
	p.send(`{"type":"hello","id":"h","clientId":"test","protocolVersion":3,"caps":["hosts.v1","share-work.v1"]}`)
	gotHosts, gotTasks := false, false
	for !gotHosts || !gotTasks {
		m := p.recv()
		gotHosts = gotHosts || m["type"] == "host.list"
		gotTasks = gotTasks || m["type"] == "machine.tasks.list"
	}
	host, err := manager.Add(hosts.Target{Kind: hosts.KindAlias, Name: "build-box"}, "Build box")
	if err != nil {
		t.Fatal(err)
	}
	for {
		m := p.recv()
		if m["type"] != "machine.tasks.list" {
			continue
		}
		for _, item := range m["items"].([]any) {
			if item.(map[string]any)["machineId"] == host.ID {
				return
			}
		}
	}
}
