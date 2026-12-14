package preview

import (
	"net"
	"os"
	"testing"
)

func TestAConnHeldByThisUserIsNoOtherUsers(t *testing.T) {
	ln, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	client, err := net.Dial("tcp4", ln.Addr().String())
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	server, err := ln.Accept()
	if err != nil {
		t.Fatal(err)
	}
	defer server.Close()
	if !heldBy(server, os.Getuid()) {
		t.Error("this user's own conn was refused")
	}
	if heldBy(server, os.Getuid()+1) {
		t.Error("another user was taken for the conn's owner")
	}
}

func TestAConnNobodyHoldsIsRefused(t *testing.T) {
	ln, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	client, err := net.Dial("tcp4", ln.Addr().String())
	if err != nil {
		t.Fatal(err)
	}
	server, err := ln.Accept()
	if err != nil {
		t.Fatal(err)
	}
	defer server.Close()
	client.Close()
	if sameUser(server) {
		t.Error("a conn whose other end is closed passed")
	}
}
