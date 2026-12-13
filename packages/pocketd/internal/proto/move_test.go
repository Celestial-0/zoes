package proto

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func TestMoveFramesMatchTheSharedGoldenContract(t *testing.T) {
	v := SessionMove{RequestID: "move-1", AgentID: "a1", MachineID: "vps", MachineName: "vps", SourceName: "this Mac", SourcePath: "/Users/me/app/feat", Provider: "claude", State: "waiting", Step: "packing", Held: []MoveHeld{{ID: "p1", Text: "Run the tests"}}, AskedBy: "owner:desktop", AllowedBy: "owner:desktop", CanDelete: true}
	frames := map[string]any{"session_move_waiting": NewSessionMoveUpdate(v), "session_move_list": NewSessionMoveList([]SessionMove{v})}
	for _, state := range []string{"packing", "sending", "opening", "moved", "failed"} {
		w := v
		w.State = state
		if state == "sending" || state == "opening" {
			w.Step = state
		}
		if state == "moved" {
			w.NewAgentID = "vps/a2"
			w.NewPath = "/home/dev/app/feat"
			w.MovedAt = 14800000
		}
		if state == "failed" {
			w.Reason = "The connection closed"
		}
		frames["session_move_"+state] = NewSessionMoveUpdate(w)
	}
	for name, v := range frames {
		t.Run(name, func(t *testing.T) {
			raw, err := json.MarshalIndent(v, "", "  ")
			if err != nil {
				t.Fatal(err)
			}
			file := filepath.Join("testdata", "golden", "server", name+".json")
			if os.Getenv("UPDATE_GOLDEN") == "1" {
				if err := os.WriteFile(file, append(raw, '\n'), 0600); err != nil {
					t.Fatal(err)
				}
			}
			got, err := os.ReadFile(file)
			if err != nil {
				t.Fatal(err)
			}
			if string(got) != string(raw)+"\n" {
				t.Fatalf("golden differs: %s", raw)
			}
		})
	}
}
func TestMoveRequestIDsCannotTraverse(t *testing.T) {
	for _, id := range []string{"../x", "a/b", "", "a\\b"} {
		raw, _ := json.Marshal(map[string]any{"type": "session.move", "id": "1", "requestId": id, "agentId": "a1", "machineId": "vps", "now": false})
		if _, err := DecodeClient(raw); err == nil {
			t.Fatal(string(raw))
		}
	}
}
