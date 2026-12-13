package move

import (
	"context"
	"crypto/rand"
	"encoding/json"
	"errors"

	"pocketd/internal/proto"
)

type guard struct {
	Agent, Request, Mode string
	Held                 []proto.MoveHeld
}

func (m *Manager) Guard(ctx context.Context, agent, request, mode string) ([]proto.MoveHeld, error) {
	if !safeID(request) || agent == "" {
		return nil, errors.New("invalid move guard")
	}
	m.mu.Lock()
	g := m.guards[agent]
	if g != nil && g.Request != request {
		m.mu.Unlock()
		return nil, errors.New("The session is already moving")
	}
	if g == nil {
		g = &guard{Agent: agent, Request: request, Held: []proto.MoveHeld{}}
	}
	switch mode {
	case "wait", "freeze", "release":
		g.Mode = mode
	case "complete":
		_, err := m.db.Exec(`DELETE FROM session_move_guards WHERE agent_id=?`, agent)
		if err == nil {
			delete(m.guards, agent)
		}
		m.mu.Unlock()
		return nil, err
	default:
		m.mu.Unlock()
		return nil, errors.New("invalid move guard action")
	}
	if err := m.saveGuard(g); err != nil {
		m.mu.Unlock()
		return nil, err
	}
	m.guards[agent] = g
	held := append([]proto.MoveHeld{}, g.Held...)
	m.mu.Unlock()
	if mode == "release" {
		for _, h := range held {
			if err := m.runtime.Deliver(ctx, agent, "move-message:"+request+":source:"+h.ID, h.Text); err != nil {
				return nil, err
			}
		}
		return m.Guard(ctx, agent, request, "complete")
	}
	return held, nil
}
func (m *Manager) saveGuard(g *guard) error {
	raw, err := json.Marshal(g)
	if err != nil {
		return err
	}
	_, err = m.db.Exec(`INSERT INTO session_move_guards(agent_id,saved) VALUES(?,?) ON CONFLICT(agent_id) DO UPDATE SET saved=excluded.saved`, g.Agent, string(raw))
	return err
}
func (m *Manager) holdGuard(agent, id, text string) (bool, error) {
	g := m.guards[agent]
	if g == nil || g.Mode == "release" {
		return false, nil
	}
	if g.Mode != "wait" {
		return true, errors.New("Prompts wait until the move finishes")
	}
	for _, h := range g.Held {
		if h.ID == id {
			if h.Text != text {
				return true, errors.New("message id was already used")
			}
			return true, nil
		}
	}
	if id == "" {
		id = rand.Text()
	}
	g.Held = append(g.Held, proto.MoveHeld{ID: id, Text: text})
	return true, m.saveGuard(g)
}

func (m *Manager) Busy(ctx context.Context, agent string) (bool, error) {
	return m.runtime.Busy(ctx, agent)
}
func (m *Manager) Interrupt(ctx context.Context, agent string) error {
	return m.runtime.Interrupt(ctx, agent)
}
