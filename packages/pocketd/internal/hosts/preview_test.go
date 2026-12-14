package hosts

import (
	"context"
	"encoding/json"
	"io"
	"net"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"testing"
	"time"

	"pocketd/internal/ops"
	"pocketd/internal/proto"
)

func previewOnly(t *testing.T) {
	t.Helper()
	if runtime.GOOS != "linux" && runtime.GOOS != "darwin" {
		t.Skip("a host's pages open only on Linux and macOS")
	}
}

func accepts(port int) bool {
	c, err := net.DialTimeout("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(port)), time.Second)
	if err == nil {
		c.Close()
	}
	return err == nil
}

func TestAnOnlineHostThatCanTunnelGetsAProxyThatClosesWhenItsLinkEnds(t *testing.T) {
	previewOnly(t)
	s, socket, _ := watchingWith(t, []string{proto.CapPortTunnel}, func(int32) bool { return true })
	ctx, cancel := context.WithCancel(context.Background())
	done := watch(s, ctx, socket)
	eventually(t, "never got a preview port", func() bool { return s.link().Preview != 0 })
	port := s.link().Preview
	if l := s.link(); l.State != StateOnline || !accepts(port) {
		t.Fatalf("%+v", l)
	}
	cancel()
	if got := <-done; got.e != endStop {
		t.Fatalf("%+v", got)
	}
	eventually(t, "the proxy outlived the link", func() bool { return !accepts(port) })
}

func TestTheProxyClosesWhenTheTunnelEndsWhileTheSupervisorLives(t *testing.T) {
	previewOnly(t)
	s, socket, _ := watchingWith(t, []string{proto.CapPortTunnel}, func(int32) bool { return true })
	done := watch(s, context.Background(), socket)
	eventually(t, "never got a preview port", func() bool { return s.link().Preview != 0 })
	port := s.link().Preview
	s.events <- event{evExited, 1}
	if got := <-done; got.e != endExited {
		t.Fatalf("%+v", got)
	}
	eventually(t, "the proxy outlived the tunnel", func() bool { return !accepts(port) })
}

func TestAHostWithoutThePortTunnelCapGetsNoProxy(t *testing.T) {
	previewOnly(t)
	s, socket, asked := watchingWith(t, []string{"fs.v1"}, func(int32) bool { return true })
	ctx, cancel := context.WithCancel(context.Background())
	done := watch(s, ctx, socket)
	eventually(t, "never asked twice", func() bool { return asked.Load() >= 2 && s.link().State == StateOnline })
	if l := s.link(); l.Preview != 0 {
		t.Fatalf("%+v", l)
	}
	cancel()
	<-done
}

func TestADialToAWindowsHostsPocketdSendsTheOwnerTokenAndKeepsWhatFollowsTheReply(t *testing.T) {
	dir, err := os.MkdirTemp(socketBase(), "pv")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.RemoveAll(dir) })
	socket := filepath.Join(dir, "p.sock")
	ln, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { ln.Close() })
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go func() {
				defer c.Close()
				var m ops.Msg
				if json.NewDecoder(c).Decode(&m) != nil {
					return
				}
				if m.Op != "auth" || m.Token != "tok" {
					c.Write([]byte(`{"ev":"error","error":"not an owner token"}` + "\n"))
					return
				}
				c.Write([]byte(`{"ev":"ok"}` + "\nXYZ"))
			}()
		}
	}()
	c, err := dialOps(socket, "tok")
	if err != nil {
		t.Fatal(err)
	}
	defer c.Close()
	got := make([]byte, 3)
	if _, err := io.ReadFull(c, got); err != nil || string(got) != "XYZ" {
		t.Fatalf("got %q %v", got, err)
	}
	if c, err := dialOps(socket, "wrong"); err == nil {
		c.Close()
		t.Fatal("a wrong token signed in")
	}
}
