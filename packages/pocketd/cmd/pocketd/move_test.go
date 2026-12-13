package main

import (
	"context"
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/broker"
	"pocketd/internal/hub"
	"pocketd/internal/orch"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
	"pocketd/internal/wsserver"
)

type pendingMoveTurn struct {
	started chan struct{}
	finish  chan struct{}
}

func (p pendingMoveTurn) Run(_ context.Context, e orch.Effect) (map[string]any, error) {
	if e.Kind == orch.EffTurnStart {
		close(p.started)
		<-p.finish
	}
	return nil, nil
}

func TestAMoveWaitsForQueuedPendingAndRunningTurnStartsWhileTheAgentStillReadsIdle(t *testing.T) {
	for _, state := range []string{"queued", "pending", "running"} {
		t.Run(state, func(t *testing.T) {
			store, err := orch.Open(t.TempDir())
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { store.Close() })
			projects, err := registry.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")))
			if err != nil {
				t.Fatal(err)
			}
			project := t.TempDir()
			if err = projects.AddProject(project, nil); err != nil {
				t.Fatal(err)
			}
			feed := hub.New()
			reg := agent.NewRegistry(feed)
			sink := orch.NewSink(store)
			reg.Sink = sink
			a := reg.Add("source", project, "claude", quietDriver{})
			block := pendingMoveTurn{started: make(chan struct{}), finish: make(chan struct{})}
			e := orch.NewEngine(store, block)
			e.Pause()
			t.Cleanup(func() { e.Close(); sink.Close() })
			r := moveRuntime{ws: &wsserver.Server{Agents: reg, Registry: projects, Broker: broker.New(feed)}, o: &orchestrator{store: store, engine: e}}
			if state == "queued" {
				a.Working()
			}
			sink.Flush()
			receipt, err := e.Dispatch(orch.NewCommand("prompt", orch.CmdMessageSend, "source", orch.SendPayload{Text: "next turn"}))
			if err != nil {
				t.Fatal(err)
			}
			if state == "queued" {
				a.TurnEnded(false)
				sink.Flush()
			}
			if state == "running" {
				e.Resume()
				select {
				case <-block.started:
				case <-time.After(3 * time.Second):
					t.Fatal("turn start did not run")
				}
			}
			busy, err := r.Busy(t.Context(), "source")
			if err != nil || !busy {
				t.Errorf("move saw %s turn start as idle: busy=%v err=%v", state, busy, err)
			}
			close(block.finish)
			if state == "running" {
				if err = e.Wait(receipt.Effects, 3*time.Second); err != nil {
					t.Fatal(err)
				}
				if busy, err = r.Busy(t.Context(), "source"); err != nil || busy {
					t.Errorf("completed start still busy: %v, %v", busy, err)
				}
			}
		})
	}
}
