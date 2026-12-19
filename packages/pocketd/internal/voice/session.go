package voice

import (
	"io"
	"sync"

	"pocketd/internal/vt"
)

type console interface {
	io.ReadWriter
	// Close ends the process and everything it started.
	Close() error
}

type session struct {
	con  console
	done chan struct{}
	kill func()

	mu    sync.Mutex // guards vt and final; a VT isn't safe for concurrent use
	vt    *vt.VT
	final string
}

func newSession(con console, cols, rows int) (*session, error) {
	t, err := vt.New(cols, rows, func(b []byte) { con.Write(b) })
	if err != nil {
		con.Close()
		return nil, err
	}
	s := &session{con: con, done: make(chan struct{}), vt: t}
	s.kill = sync.OnceFunc(func() { con.Close() })
	go s.pump()
	return s, nil
}

func (s *session) pump() {
	buf := make([]byte, 32*1024)
	for {
		n, err := s.con.Read(buf)
		if n > 0 {
			s.mu.Lock()
			s.vt.Write(buf[:n])
			s.mu.Unlock()
		}
		if err != nil {
			break
		}
	}
	s.mu.Lock()
	s.final = s.vt.Plain()
	s.vt.Free()
	s.vt = nil
	s.mu.Unlock()
	close(s.done)
}

// screen is the visible text; after the process ends, what it last drew.
func (s *session) screen() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.vt == nil {
		return s.final
	}
	return s.vt.Plain()
}

func (s *session) write(text string) { s.con.Write([]byte(text)) }
