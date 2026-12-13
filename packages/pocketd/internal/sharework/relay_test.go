package sharework

import (
	"context"
	"encoding/json"
	"pocketd/internal/proto"
	"testing"
	"time"
)

func TestHostRelayingIsOffUntilTheMacTurnsItOn(t *testing.T) {
	s := service(t)
	detach := s.Attach(func(any) {})
	defer detach()
	if s.HasBridge() {
		t.Fatal("enabled by default")
	}
	if _, err := s.Relay(t.Context(), proto.TaskRequest{RequestID: "r"}); err == nil {
		t.Fatal("sent while off")
	}
	s.Enable(true)
	if !s.HasBridge() {
		t.Fatal("not enabled")
	}
}

func TestCancellingARelaySendsOnlyItsTaskIDOnTheExistingConnection(t *testing.T) {
	s := service(t)
	sent := make(chan map[string]any, 2)
	detach := s.Attach(func(v any) {
		b, _ := json.Marshal(v)
		var frame map[string]any
		json.Unmarshal(b, &frame)
		sent <- frame
	})
	defer detach()
	s.Enable(true)
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	done := make(chan error, 1)
	go func() {
		_, err := s.Relay(ctx, proto.TaskRequest{Type: "task.request", RequestID: "task-1", Caller: "parent", MachineID: "this-mac", Brief: "hang"})
		done <- err
	}()
	<-sent
	cancel()
	if err := <-done; err != context.Canceled {
		t.Fatal(err)
	}
	select {
	case frame := <-sent:
		if len(frame) != 2 || frame["type"] != "task.cancel" || frame["requestId"] != "task-1" {
			t.Fatal(frame)
		}
	case <-time.After(time.Second):
		t.Fatal("cancellation never reached the existing connection")
	}
}
func TestAHostUsesOnlyTheConnectionTheMacAlreadyHolds(t *testing.T) {
	s := service(t)
	detach := s.Attach(func(v any) {
		r := v.(proto.TaskRequest)
		s.Reply(proto.TaskResult{RequestID: r.RequestID, Summary: "done", Branch: "zoes/task-test"})
	})
	defer detach()
	s.Enable(true)
	result, err := s.Relay(t.Context(), proto.TaskRequest{Type: "task.request", RequestID: "r", Caller: "a", MachineID: "this-mac", Brief: "test"})
	if err != nil || result.Branch != "zoes/task-test" {
		t.Fatal(result, err)
	}
}
func TestAnOldConnectionClosingDoesNotDisableItsReplacement(t *testing.T) {
	s := service(t)
	old := s.Attach(func(any) {})
	detach := s.Attach(func(any) {})
	defer detach()
	s.Enable(true)
	old()
	if !s.HasBridge() {
		t.Fatal("replacement detached")
	}
}
