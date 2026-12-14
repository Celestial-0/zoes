package main

import (
	"testing"

	"pocketd/internal/proto"
)

func TestAnAliasAlreadyAddedIsFoundByItsWholeTarget(t *testing.T) {
	hosts := []proto.Host{
		{ID: "a", Target: proto.HostTarget{Kind: "address", Addr: "box"}},
		{ID: "r", Target: proto.HostTarget{Kind: "alias", Name: "box", User: "root"}},
		{ID: "b", Target: proto.HostTarget{Kind: "alias", Name: "box"}},
	}
	if h, ok := aliasHost(hosts, "box"); !ok || h.ID != "b" {
		t.Fatalf("got %v %v", h.ID, ok)
	}
	if _, ok := aliasHost(hosts, "other"); ok {
		t.Fatal("found an alias never added")
	}
}
