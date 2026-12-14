//go:build linux || darwin

// Package preview serves one host's Terminal ports to this machine's browser as a loopback SOCKS5 proxy, each CONNECT
// riding a port.dial tunnel to the host's pocketd.
package preview

import (
	"bufio"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/netip"
	"slices"
	"strings"
	"time"
)

const (
	handshakeWithin = 10 * time.Second
	replyWithin     = 15 * time.Second
)

// Serve listens on 127.0.0.1 for SOCKS5 connections from this user and tunnels each one through a conn dial opens to
// the host, until ctx ends. It returns the port.
func Serve(ctx context.Context, dial func() (net.Conn, error)) (int, error) {
	return serve(ctx, dial, sameUser)
}

func serve(ctx context.Context, dial func() (net.Conn, error), allowed func(net.Conn) bool) (int, error) {
	ln, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		return 0, err
	}
	stop := context.AfterFunc(ctx, func() { ln.Close() })
	go func() {
		defer stop()
		for {
			c, err := ln.Accept()
			if errors.Is(err, net.ErrClosed) {
				return
			}
			if err != nil {
				// Out of file descriptors and the like pass; the port stays advertised, so it must keep answering.
				time.Sleep(50 * time.Millisecond)
				continue
			}
			go handle(ctx, c, dial, allowed)
		}
	}()
	return ln.Addr().(*net.TCPAddr).Port, nil
}

const (
	replyOK          = 0x00
	replyFailure     = 0x01
	replyNotAllowed  = 0x02
	replyRefused     = 0x05
	replyBadCommand  = 0x07
	replyBadAddrType = 0x08
	cmdConnect       = 0x01
)

// handle runs one proxy conn. The uid check comes before any read, so another user's bytes are never parsed.
func handle(ctx context.Context, c net.Conn, dial func() (net.Conn, error), allowed func(net.Conn) bool) {
	defer c.Close()
	if !allowed(c) {
		return
	}
	defer context.AfterFunc(ctx, func() { c.Close() })()
	c.SetDeadline(time.Now().Add(handshakeWithin))
	r := bufio.NewReader(c)
	port, code := negotiate(r, c)
	if code != replyOK {
		return
	}
	c.SetDeadline(time.Time{})
	up, err := dial()
	if err != nil {
		reply(c, replyFailure)
		return
	}
	defer up.Close()
	defer context.AfterFunc(ctx, func() { up.Close() })()
	upr, err := open(up, port)
	if err != nil {
		reply(c, replyRefused)
		return
	}
	if reply(c, replyOK) != nil {
		return
	}
	pipe(c, r, up, upr)
}

// negotiate reads the greeting and the request, answering what it refuses, and returns the port asked for.
func negotiate(r *bufio.Reader, c net.Conn) (int, byte) {
	var head [2]byte
	if _, err := io.ReadFull(r, head[:]); err != nil || head[0] != 5 {
		return 0, replyFailure
	}
	methods := make([]byte, head[1])
	if _, err := io.ReadFull(r, methods); err != nil {
		return 0, replyFailure
	}
	if !slices.Contains(methods, 0) {
		c.Write([]byte{5, 0xFF})
		return 0, replyFailure
	}
	if _, err := c.Write([]byte{5, 0}); err != nil {
		return 0, replyFailure
	}
	var req [4]byte
	if _, err := io.ReadFull(r, req[:]); err != nil || req[0] != 5 {
		return 0, replyFailure
	}
	host, err := readHost(r, req[3])
	if err != nil {
		reply(c, replyBadAddrType)
		return 0, replyBadAddrType
	}
	var p [2]byte
	if _, err := io.ReadFull(r, p[:]); err != nil {
		return 0, replyFailure
	}
	switch {
	case req[1] != cmdConnect:
		reply(c, replyBadCommand)
		return 0, replyBadCommand
	case !loopback(host):
		reply(c, replyNotAllowed)
		return 0, replyNotAllowed
	}
	return int(binary.BigEndian.Uint16(p[:])), replyOK
}

var errAddrType = errors.New("unknown address type")

// readHost reads a request's destination of address type atyp: a name, or an IP in its text form.
func readHost(r *bufio.Reader, atyp byte) (string, error) {
	var n int
	switch atyp {
	case 1:
		n = 4
	case 4:
		n = 16
	case 3:
		l, err := r.ReadByte()
		if err != nil {
			return "", err
		}
		b := make([]byte, l)
		_, err = io.ReadFull(r, b)
		return string(b), err
	default:
		return "", errAddrType
	}
	b := make([]byte, n)
	if _, err := io.ReadFull(r, b); err != nil {
		return "", err
	}
	a, _ := netip.AddrFromSlice(b)
	return a.String(), nil
}

// loopback is whether host is localhost, a name under it, an IPv4 loopback address or ::1.
func loopback(host string) bool {
	h := strings.ToLower(host)
	if h == "localhost" || strings.HasSuffix(h, ".localhost") {
		return true
	}
	a, err := netip.ParseAddr(h)
	return err == nil && (a.Is4() && a.IsLoopback() || a == netip.IPv6Loopback())
}

// open asks the host's pocketd for a tunnel to port and returns what its conn sends after the reply.
func open(up net.Conn, port int) (*bufio.Reader, error) {
	up.SetDeadline(time.Now().Add(replyWithin))
	defer up.SetDeadline(time.Time{})
	if _, err := fmt.Fprintf(up, "{\"op\":\"port.dial\",\"id\":\"1\",\"port\":%d}\n", port); err != nil {
		return nil, err
	}
	r := bufio.NewReader(up)
	line, err := r.ReadSlice('\n')
	if err != nil {
		return nil, err
	}
	var m struct{ Ev, Error string }
	if err := json.Unmarshal(line, &m); err != nil {
		return nil, err
	}
	if m.Ev != "ok" {
		return nil, errors.New(m.Error)
	}
	return r, nil
}

func reply(c net.Conn, code byte) error {
	_, err := c.Write([]byte{5, code, 0, 1, 0, 0, 0, 0, 0, 0})
	return err
}

// pipe copies both ways until each side has ended; an error on one closes both.
func pipe(a net.Conn, ar io.Reader, b net.Conn, br io.Reader) {
	done := make(chan struct{}, 2)
	cp := func(dst net.Conn, src io.Reader) {
		if _, err := io.Copy(dst, src); err != nil {
			a.Close()
			b.Close()
		} else if w, ok := dst.(interface{ CloseWrite() error }); ok {
			w.CloseWrite()
		}
		done <- struct{}{}
	}
	go cp(b, ar)
	go cp(a, br)
	<-done
	<-done
}
