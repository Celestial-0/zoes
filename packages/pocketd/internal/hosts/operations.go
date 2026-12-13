package hosts

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"time"

	"pocketd/internal/ops"
)

func (m *Manager) Operation(ctx context.Context, id string, msg ops.Msg) (ops.Msg, error) {
	if _, err := m.connected(ctx, id); err != nil {
		return ops.Msg{}, err
	}
	socket, token, _ := m.Endpoint(id)
	conn, err := (&net.Dialer{}).DialContext(ctx, "unix", socket)
	if err != nil {
		return ops.Msg{}, err
	}
	defer conn.Close()
	deadline := time.Now().Add(16 * time.Minute)
	if d, ok := ctx.Deadline(); ok && d.Before(deadline) {
		deadline = d
	}
	_ = conn.SetDeadline(deadline)
	stop := context.AfterFunc(ctx, func() { conn.Close() })
	defer stop()
	enc, dec := json.NewEncoder(conn), json.NewDecoder(conn)
	call := func(v ops.Msg) (ops.Msg, error) {
		if err := enc.Encode(v); err != nil {
			return ops.Msg{}, err
		}
		var r ops.Msg
		if err := dec.Decode(&r); err != nil {
			return r, err
		}
		if r.Ev == "error" {
			return r, errors.New(r.Error)
		}
		return r, nil
	}
	if token != "" {
		if _, err := call(ops.Msg{Op: "auth", Token: token}); err != nil {
			return ops.Msg{}, err
		}
	}
	return call(msg)
}
func (m *Manager) Call(ctx context.Context, id, want string, msg map[string]any) ([]byte, error) {
	r, err := m.connected(ctx, id)
	if err != nil {
		return nil, err
	}
	return r.client.Call(ctx, want, msg)
}

func (m *Manager) MovePrompt(ctx context.Context, host, agent, key, text string) error {
	r, err := m.connected(ctx, host)
	if err != nil {
		return err
	}
	_, err = r.client.call(ctx, key, "ack", map[string]any{"type": "agent.prompt", "agentId": agent, "text": text, "queue": true})
	return err
}

func Disconnected(err error) bool {
	var network net.Error
	var offline Offline
	return errors.Is(err, errClientClosed) || errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF) || errors.As(err, &network) || errors.As(err, &offline)
}
