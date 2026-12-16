package e2e

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"

	"pocketd/internal/proto"
)

func TestALiveActivityWithNothingBusyShowsTheSessionThatFinishedLast(t *testing.T) {
	type send struct {
		Handle  string          `json:"handle"`
		Payload json.RawMessage `json:"payload"`
	}
	var mu sync.Mutex
	var sent []send
	relay := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		mu.Lock()
		var s send
		if err := json.Unmarshal(body, &s); err != nil {
			t.Errorf("the relay got %s: %v", body, err)
		}
		sent = append(sent, s)
		mu.Unlock()
		w.Write([]byte(`{"apnsId":"x"}`))
	}))
	t.Cleanup(relay.Close)

	h, desk, _, first := chatClaude(t)
	if out, code := h.Pocketd("config", "set", "push.relay", relay.URL); code != 0 {
		t.Fatalf("config set push.relay: %s", out)
	}
	desk.Prompt(first, "hello")
	desk.WaitStatus(first, "done")
	create(desk, "r2", inRepo(h, map[string]any{"chat": true}))
	second := reply(desk, "agent.created", "error")
	last := second.AgentID
	h.WaitScreen(second.TerminalID, "fake claude ready")
	desk.Prompt(last, "hello")
	desk.WaitStatus(last, "done")

	phone := h.Paired(proto.CapPush)
	phone.Send(map[string]any{"type": "push.register", "id": "pr", "key": "q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA=", "env": "production",
		"alert":    map[string]any{"handle": "YWxlcnQ", "secret": "c2VjcmV0", "expiresAt": 1800000000},
		"prefs":    map[string]any{"needsYou": true, "done": true, "failed": true, "automations": false, "details": false},
		"frequent": true})
	if m := phone.WaitFor("the register's reply", func(m Message) bool { return m.ID == "pr" }); m.Type != "ack" {
		t.Fatalf("push.register: %s", m.Raw)
	}
	phone.Send(map[string]any{"type": "push.activity", "id": "pa", "activityId": "A1",
		"handle": map[string]any{"handle": "YWN0aXZpdHk", "secret": "c2VjcmV0Mw", "expiresAt": 1800000000}})
	phone.WaitFor("the activity's ack", func(m Message) bool { return m.Type == "ack" && m.ID == "pa" })

	var top struct {
		Aps struct {
			State struct {
				Unseen int `json:"unseen"`
				Top    struct {
					Slot   string `json:"slot"`
					Status string `json:"status"`
				} `json:"top"`
			} `json:"content-state"`
		} `json:"aps"`
	}
	h.eventually("the activity's update at the relay", func() bool {
		mu.Lock()
		defer mu.Unlock()
		for _, s := range sent {
			if s.Handle == "YWN0aXZpdHk" {
				return json.Unmarshal(s.Payload, &top) == nil
			}
		}
		return false
	})
	if st := top.Aps.State; st.Unseen != 2 || st.Top.Slot != last || st.Top.Status != "done" {
		t.Fatalf("top %+v, want %s (the first was %s)", st, last, first)
	}
}
