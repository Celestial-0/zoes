package orchhost

import (
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/hub"
	sessionmove "pocketd/internal/move"
	"pocketd/internal/orch"
	"pocketd/internal/statedb/dbtest"
)

type moveDriver struct {
	agent.Driver
	agent   *agent.Agent
	prompts atomic.Int32
}

func (d *moveDriver) Prompt(string) error {
	d.prompts.Add(1)
	d.agent.Working()
	return nil
}

func TestAMoveHoldsQueuedAndCommittedTurnStartsBeforeTheyReachTheDriver(t *testing.T) {
	for _, queued := range []bool{true, false} {
		for _, mode := range []string{"wait", "freeze"} {
			name := "committed/" + mode
			if queued {
				name = "queued/" + mode
			}
			t.Run(name, func(t *testing.T) {
				moves, err := sessionmove.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), nil)
				if err != nil {
					t.Fatal(err)
				}
				store, err := orch.Open(t.TempDir())
				if err != nil {
					t.Fatal(err)
				}
				t.Cleanup(func() { store.Close() })
				reg := agent.NewRegistry(hub.New())
				sink := orch.NewSink(store)
				reg.Sink = sink
				d := &moveDriver{}
				d.agent = reg.Add("source", "/project", "claude", d)
				h := &Host{Registry: reg, Moves: moves}
				e := orch.NewEngine(store, h)
				h.SetEngine(e)
				e.Agent = AgentInfo
				e.Pause()
				t.Cleanup(func() { e.Close(); sink.Close() })
				if queued {
					d.agent.Working()
				}
				sink.Flush()
				receipt, err := e.Dispatch(orch.NewCommand("prompt", orch.CmdMessageSend, "source", orch.SendPayload{Text: "next turn", Origin: orch.OriginUser}))
				if err != nil {
					t.Fatal(err)
				}
				if queued && mode == "wait" {
					if _, err = e.Dispatch(orch.NewCommand("prompt-2", orch.CmdMessageSend, "source", orch.SendPayload{Text: "another turn", Origin: orch.OriginUser})); err != nil {
						t.Fatal(err)
					}
				}
				if _, err = moves.Guard(t.Context(), "source", "move", mode); err != nil {
					t.Fatal(err)
				}
				if queued {
					d.agent.TurnEnded(false)
					sink.Flush()
					if _, err = e.Dispatch(orch.NewCommand("idle", orch.CmdParentIdle, "source", nil)); err != nil {
						t.Fatal(err)
					}
				}
				e.Resume()
				if queued {
					if _, err = e.DispatchWait(orch.NewCommand("barrier", orch.CmdSessionOrganize, "source", orch.OrganizePayload{Action: "pin"}), 3*time.Second); err != nil {
						t.Fatal(err)
					}
				} else {
					err = e.Wait(receipt.Effects, 3*time.Second)
					if mode == "wait" && err != nil || mode == "freeze" && (err == nil || !strings.Contains(err.Error(), "Prompts wait until the move finishes")) {
						t.Fatalf("committed turn start during %s: %v", mode, err)
					}
				}
				if queued && mode == "wait" {
					deadline := time.Now().Add(3 * time.Second)
					for {
						entries, err := store.Queue("source", true)
						if err != nil {
							t.Fatal(err)
						}
						if len(entries) == 0 || time.Now().After(deadline) {
							break
						}
						time.Sleep(time.Millisecond)
					}
				}
				if got := d.prompts.Load(); got != 0 {
					t.Errorf("source started %d turns during %s", got, mode)
				}
				held, err := moves.Guard(t.Context(), "source", "move", mode)
				if err != nil {
					t.Fatal(err)
				}
				want := 1
				if queued {
					want = 2
				}
				if mode == "wait" && (len(held) != want || held[0].Text != "next turn" || queued && held[1].Text != "another turn") {
					t.Errorf("queued prompt was not held for the destination: %+v", held)
				}
			})
		}
	}
}
