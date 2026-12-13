package sharework

import (
	"context"
	"errors"
	"sync"

	"pocketd/internal/proto"
)

type bridge struct {
	mu         sync.Mutex
	generation uint64
	send       func(any)
	enabled    bool
	waits      map[string]chan proto.TaskResult
}

func HostMayRequest(enabled bool, targetPolicy string) bool {
	return enabled && targetPolicy != "nothing"
}

func (s *Service) Attach(send func(any)) func() {
	s.bridge.mu.Lock()
	for _, ch := range s.bridge.waits {
		close(ch)
	}
	s.bridge.generation++
	generation := s.bridge.generation
	s.bridge.send = send
	s.bridge.waits = map[string]chan proto.TaskResult{}
	s.bridge.enabled = false
	s.bridge.mu.Unlock()
	return func() {
		s.bridge.mu.Lock()
		defer s.bridge.mu.Unlock()
		if s.bridge.generation != generation {
			return
		}
		s.bridge.send = nil
		s.bridge.enabled = false
		for _, c := range s.bridge.waits {
			close(c)
		}
		s.bridge.waits = nil
	}
}
func (s *Service) Enable(enabled bool) {
	s.bridge.mu.Lock()
	defer s.bridge.mu.Unlock()
	s.bridge.enabled = enabled
}
func (s *Service) HasBridge() bool {
	s.bridge.mu.Lock()
	defer s.bridge.mu.Unlock()
	return s.bridge.send != nil && s.bridge.enabled
}
func (s *Service) Relay(ctx context.Context, r proto.TaskRequest) (proto.TaskResult, error) {
	s.bridge.mu.Lock()
	if s.bridge.send == nil || !s.bridge.enabled {
		s.bridge.mu.Unlock()
		return proto.TaskResult{}, errors.New("Tasks through the Mac are off")
	}
	ch := make(chan proto.TaskResult, 1)
	s.bridge.waits[r.RequestID] = ch
	send := s.bridge.send
	s.bridge.mu.Unlock()
	defer func() { s.bridge.mu.Lock(); delete(s.bridge.waits, r.RequestID); s.bridge.mu.Unlock() }()
	send(r)
	select {
	case result, ok := <-ch:
		if !ok {
			return result, errors.New("The Mac disconnected")
		}
		if result.Error != "" {
			return result, errors.New(result.Error)
		}
		return result, nil
	case <-ctx.Done():
		send(map[string]any{"type": "task.cancel", "requestId": r.RequestID})
		return proto.TaskResult{}, ctx.Err()
	}
}
func (s *Service) Reply(r proto.TaskResult) {
	s.bridge.mu.Lock()
	defer s.bridge.mu.Unlock()
	if ch := s.bridge.waits[r.RequestID]; ch != nil {
		select {
		case ch <- r:
		default:
		}
	}
}
