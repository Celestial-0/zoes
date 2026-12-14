package wsserver

import (
	"path/filepath"
	"testing"

	sessionmove "pocketd/internal/move"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

func withMoves(t *testing.T) func(*Server) {
	t.Helper()
	m, err := sessionmove.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), nil)
	if err != nil {
		t.Fatal(err)
	}
	return func(s *Server) { s.Moves = m }
}

func TestAnIDLessPromptStillReachesTheAgentWhenNoMoveIsActive(t *testing.T) {
	gate, opt := withGate()
	close(gate.gate)
	p, _ := onSocket(t, withEngine(t), withMoves(t), opt)
	p.helloAs("old-client")
	p.send(`{"type":"agent.prompt","id":"","agentId":"a2","text":"legacy"}`)
	if m := p.msg(); m["type"] != "ack" {
		t.Fatal(m)
	}
	if got := gate.prompts(); len(got) != 1 || got[0] != "legacy" {
		t.Fatalf("the agent got %q", got)
	}
}

func TestAPromptResentDuringAMoveReplaysItsReceiptInsteadOfBeingHeld(t *testing.T) {
	gate, opt := withGate()
	close(gate.gate)
	var s *Server
	p, redial := onSocket(t, withEngine(t), withMoves(t), opt, func(srv *Server) { s = srv })
	p.helloAs("c", proto.CapDelivery)
	p.send(prompt)
	p.msg()
	p.msg()
	if _, err := s.Moves.Guard(t.Context(), "a2", "m1", "wait"); err != nil {
		t.Fatal(err)
	}
	redial()
	p.helloAs("c", proto.CapDelivery)
	p.send(prompt)
	if m := p.msg(); m["type"] != "ack" || m["id"] != "p1" {
		t.Fatal(m)
	}
	if m := p.msg(); m["type"] != "agent.delivery" || m["state"] != "started" {
		t.Fatal(m)
	}
	p.send(`{"type":"agent.prompt","id":"p1","agentId":"a2","text":"changed"}`)
	if m := p.msg(); m["type"] != "error" || m["message"] != "This request id was already used with a different request" {
		t.Fatal(m)
	}
	p.send(`{"type":"agent.prompt","id":"p2","agentId":"a2","text":"new"}`)
	if m := p.msg(); m["type"] != "ack" || m["id"] != "p2" {
		t.Fatal(m)
	}
	if m := p.msg(); m["state"] != "queued" {
		t.Fatal(m)
	}
	held, err := s.Moves.Guard(t.Context(), "a2", "m1", "freeze")
	if err != nil || len(held) != 1 || held[0].ID != "prompt:c:p2" || held[0].Text != "new" {
		t.Fatalf("held = %v, error = %v", held, err)
	}
	if got := gate.prompts(); len(got) != 1 {
		t.Fatalf("the agent got %q", got)
	}
}

func TestIDLessPromptsAreHeldUnderDistinctIDsDuringAMove(t *testing.T) {
	var s *Server
	p, _ := onSocket(t, withMoves(t), func(srv *Server) { s = srv })
	p.helloAs("old-client")
	if _, err := s.Moves.Guard(t.Context(), "a2", "m1", "wait"); err != nil {
		t.Fatal(err)
	}
	for range 2 {
		p.send(`{"type":"agent.prompt","id":"","agentId":"a2","text":"legacy"}`)
		if m := p.msg(); m["type"] != "ack" {
			t.Fatal(m)
		}
	}
	held, err := s.Moves.Guard(t.Context(), "a2", "m1", "freeze")
	if err != nil || len(held) != 2 || held[0].ID == "" || held[1].ID == "" || held[0].ID == held[1].ID {
		t.Fatalf("held = %v, error = %v", held, err)
	}
}

func TestMoveVerbsRequireBothAnOwnerAndTheCapability(t *testing.T) {
	for _, capable := range []bool{false, true} {
		t.Run(map[bool]string{false: "old owner", true: "capable owner"}[capable], func(t *testing.T) {
			_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
				var err error
				s.Moves, err = sessionmove.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), nil)
				if err != nil {
					t.Fatal(err)
				}
			})
			defer p.ws.CloseNow()
			caps := "[]"
			if capable {
				caps = `["session-move.v1"]`
			}
			p.send(`{"type":"hello","id":"h","clientId":"test","protocolVersion":3,"caps":` + caps + `}`)
			p.recv()
			p.recv()
			if capable {
				if f := p.recv(); f["type"] != "session.move.list" {
					t.Fatal(f)
				}
			}
			p.send(`{"type":"session.move.list","id":"m"}`)
			reply := p.recv()
			want := "error"
			if capable {
				want = "session.move.list"
			}
			if reply["type"] != want {
				t.Fatal(reply)
			}
		})
	}
}

func TestAMoveWithOptionsNeedsTheOptionsCap(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), withMoves(t))
	helloWith(p, proto.CapSessionMove)
	p.recv()
	for _, extra := range []string{`"files":[]`, `"worktree":"/w/t"`, `"into":"/c/a"`} {
		p.send(`{"type":"session.move","id":"m1","requestId":"move-1","agentId":"a1","machineId":"vps","now":false,` + extra + `}`)
		if m := p.recv(); m["type"] != "error" || m["message"] != "Malformed message" {
			t.Errorf("%s: %v", extra, m)
		}
	}
}
