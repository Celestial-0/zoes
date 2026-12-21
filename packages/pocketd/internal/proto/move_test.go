package proto

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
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
			w.Reason, w.Detail = "The agent exited 1", "mise ERROR Config files in /home/dev/app/feat/mise.toml are not trusted."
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

func TestAMoveDecodesItsOptionsAndTellsNoneFromEmpty(t *testing.T) {
	m, err := DecodeClient([]byte(`{"type":"session.move","id":"1","requestId":"move-1","agentId":"a1","machineId":"vps","now":true}`))
	if err != nil || m.MoveFiles != nil || m.MoveWorktree != "" || m.MoveInto != "" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"session.move","id":"1","requestId":"move-1","agentId":"a1","machineId":"vps","now":true,"files":[]}`))
	if err != nil || m.MoveFiles == nil || len(m.MoveFiles) != 0 {
		t.Errorf("%#v, %v", m.MoveFiles, err)
	}
	m, err = DecodeClient([]byte(`{"type":"session.move","id":"1","requestId":"move-1","agentId":"a1","machineId":"vps","now":true,"files":[".env","config/dev.json"],"worktree":"/home/me/wt","into":"/home/me/code/app","copy":true}`))
	if err != nil || strings.Join(m.MoveFiles, ",") != ".env,config/dev.json" || m.MoveWorktree != "/home/me/wt" || m.MoveInto != "/home/me/code/app" || !m.MoveCopy {
		t.Errorf("%+v, %v", m, err)
	}
}

func TestAMoveWithMalformedOptionsIsRefused(t *testing.T) {
	for _, extra := range []string{`"files":null`, `"files":"a"`, `"files":[1]`, `"files":[null]`, `"worktree":1`, `"into":null`, `"copy":"yes"`} {
		raw := `{"type":"session.move","id":"1","requestId":"move-1","agentId":"a1","machineId":"vps","now":false,` + extra + `}`
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: got %v", raw, err)
		}
	}
}
