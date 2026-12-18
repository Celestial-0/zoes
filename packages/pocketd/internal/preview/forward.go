//go:build linux || darwin

package preview

import (
	"context"
	"crypto/ed25519"
	"encoding/binary"
	"errors"
	"io"
	"net"
	"time"
)

const maxForwards = 64

type forward struct {
	local, leases int
	cancel        context.CancelFunc
}

// ZPF2 signs the request (magic, big-endian target, 16 random bytes) and
// the assigned port. A new listener at a stale proxy address cannot impersonate this link.
// A refusal signs port 0, then sends its reason as text until EOF.
func (s *server) lease(ctx context.Context, c net.Conn, r io.Reader) {
	var request [22]byte
	if _, err := io.ReadFull(r, request[:]); err != nil || string(request[:4]) != "ZPF2" {
		return
	}
	answer := func(port int, reason string) error {
		signed := binary.BigEndian.AppendUint16(request[:], uint16(port))
		_, err := c.Write(append(append(signed[len(request):], ed25519.Sign(s.key, signed)...), reason...))
		return err
	}
	target := int(binary.BigEndian.Uint16(request[4:]))
	if target == 0 {
		answer(0, "No such port")
		return
	}
	// Check host eligibility before reserving a slot. Every actual request
	// still gets a fresh port.dial, even if ownership changes after this probe.
	up, err := s.dial()
	if err != nil {
		answer(0, "Couldn't reach the host")
		return
	}
	stop := context.AfterFunc(ctx, func() { up.Close() })
	_, err = open(up, target)
	stop()
	up.Close()
	if err != nil {
		answer(0, refusal(err))
		return
	}
	f := s.acquire(ctx, target)
	if f == nil {
		answer(0, "Couldn't open a local port for the preview")
		return
	}
	defer s.release(target)
	if answer(f.local, "") != nil {
		return
	}
	// Send EOF to revoke the preview, but keep the listener reserved until
	// WebKit drops its rules and closes the other half of this lease.
	defer context.AfterFunc(ctx, func() { c.(*net.TCPConn).CloseWrite() })()
	c.SetDeadline(time.Time{})
	io.ReadFull(r, request[:1])
}

func refusal(err error) string {
	var refused hostError
	switch {
	case !errors.As(err, &refused):
		return "Couldn't reach the host"
	case refused == "":
		return "The host refused the preview"
	}
	return string(refused)
}

func (s *server) acquire(ctx context.Context, target int) *forward {
	s.mu.Lock()
	defer s.mu.Unlock()
	if f := s.forwards[target]; f != nil {
		f.leases++
		return f
	}
	if len(s.forwards) >= maxForwards {
		return nil
	}
	lifetime, release := context.WithCancel(context.WithoutCancel(ctx))
	streams, stop := context.WithCancel(ctx)
	cancel := func() { stop(); release() }
	local, err := s.listen(lifetime, streams, target)
	if err != nil {
		cancel()
		return nil
	}
	f := &forward{local: local, leases: 1, cancel: cancel}
	s.forwards[target] = f
	return f
}

func (s *server) release(target int) {
	s.mu.Lock()
	defer s.mu.Unlock()
	f := s.forwards[target]
	f.leases--
	if f.leases == 0 {
		delete(s.forwards, target)
		f.cancel()
	}
}
