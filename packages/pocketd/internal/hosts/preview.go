package hosts

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"net"
	"slices"
	"time"

	"pocketd/internal/ops"
	"pocketd/internal/preview"
	"pocketd/internal/proto"
)

// previewing is the proxy to a host's own servers, served while its link is online.
type previewing struct {
	cancel context.CancelFunc
	port   int
	key    *[32]byte
}

// sync starts the proxy once st says the host can tunnel, stops it when it can't, and returns its port, 0 for none.
func (p *previewing) sync(ctx context.Context, st ops.Status, socket, token string) int {
	if !slices.Contains(st.Caps, proto.CapPortTunnel) {
		p.stop()
		return 0
	}
	if p.cancel != nil {
		return p.port
	}
	ctx, cancel := context.WithCancel(ctx)
	port, key, err := preview.Serve(ctx, func() (net.Conn, error) { return dialOps(socket, token) })
	if err != nil || port == 0 {
		cancel()
		if err != nil {
			log.Printf("hosts: preview: %v", err)
		}
		return 0
	}
	p.cancel, p.port, p.key = cancel, port, key
	return port
}

func (p *previewing) stop() {
	if p.cancel != nil {
		p.cancel()
	}
	*p = previewing{}
}

// dialOps opens a conn to the pocketd at socket, signed in with token when its owner port wants one. It reads no byte
// past the sign-in's reply, so what follows stays on the conn.
func dialOps(socket, token string) (net.Conn, error) {
	c, err := net.Dial("unix", socket)
	if err != nil || token == "" {
		return c, err
	}
	if err := signIn(c, token); err != nil {
		c.Close()
		return nil, err
	}
	return c, nil
}

func signIn(c net.Conn, token string) error { return handshake(c, ops.Msg{Op: "auth", Token: token}) }

// DialDevices opens a conn to the simulators and devices of the pocketd on host id, which speaks HTTP on it.
func (m *Manager) DialDevices(id string) (net.Conn, error) {
	socket, token, ok := m.Endpoint(id)
	if !ok {
		return nil, errors.New("That machine isn't linked")
	}
	c, err := dialOps(socket, token)
	if err != nil {
		return nil, errors.New("That machine is offline")
	}
	if err := handshake(c, ops.Msg{Op: "sim.dial", ID: "devices"}); err != nil {
		c.Close()
		return nil, errors.New("Update Zoes there to use its devices")
	}
	return c, nil
}

// handshake sends m and takes an ok for it. It reads no byte past the reply, so what follows stays on the conn.
func handshake(c net.Conn, m ops.Msg) error {
	c.SetDeadline(time.Now().Add(replyWithin))
	defer c.SetDeadline(time.Time{})
	line, err := json.Marshal(m)
	if err != nil {
		return err
	}
	if _, err := c.Write(append(line, '\n')); err != nil {
		return err
	}
	var reply []byte
	for b := make([]byte, 1); ; {
		if _, err := c.Read(b); err != nil {
			return err
		}
		if b[0] == '\n' {
			break
		}
		if reply = append(reply, b[0]); len(reply) > 4096 {
			return errors.New("the reply is too long")
		}
	}
	var got ops.Msg
	if err := json.Unmarshal(reply, &got); err != nil {
		return err
	}
	if got.Ev != "ok" {
		return errors.New(got.Error)
	}
	return nil
}
