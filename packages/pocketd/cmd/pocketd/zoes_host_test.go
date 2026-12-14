package main

import (
	"encoding/json"
	"testing"

	"pocketd/internal/proto"
)

func hostMsg(t *testing.T, v any) []byte {
	t.Helper()
	raw, err := json.Marshal(v)
	if err != nil {
		t.Fatal(err)
	}
	return raw
}

func linked(id, state, failure string) proto.Host {
	return proto.Host{ID: id, Name: "box", Link: proto.HostLinkState{State: state, Failure: failure}}
}

func TestAHostAddEndsWhenTheHostComesOnline(t *testing.T) {
	a := hostAdd{host: linked("h1", proto.LinkFailed, "not_running")}
	if done, err := a.see("host.update", hostMsg(t, proto.NewHostUpdate("", linked("h1", proto.LinkConnecting, "")))); done || err != nil {
		t.Fatalf("connecting: done=%v err=%v", done, err)
	}
	online := linked("h1", proto.LinkOnline, "")
	online.Link.Version = "0.1.92"
	if done, err := a.see("host.update", hostMsg(t, proto.NewHostUpdate("", online))); !done || err != nil {
		t.Fatalf("online: done=%v err=%v", done, err)
	}
}

func TestAHostAddWaitsOutAFailedLinkUntilItStartsAgainAfterTheInstall(t *testing.T) {
	a := hostAdd{host: linked("h1", proto.LinkConnecting, "")}
	failed := hostMsg(t, proto.NewHostList("", []proto.Host{linked("h1", proto.LinkFailed, "not_running")}))
	if done, err := a.see("host.list", failed); done || err != nil {
		t.Fatalf("before install: done=%v err=%v", done, err)
	}
	a.see("host.progress", hostMsg(t, proto.NewHostProgress("h1", false, proto.InstallProgress{Kind: "done"})))
	if _, err := a.see("host.list", failed); err != nil {
		t.Fatalf("a failure before the link starts again: %v", err)
	}
	a.see("host.update", hostMsg(t, proto.NewHostUpdate("", linked("h1", proto.LinkConnecting, ""))))
	if _, err := a.see("host.list", failed); err == nil {
		t.Fatal("a failed link after it started again should end the add")
	}
}

func TestAHostAddFailsWithTheInstallsError(t *testing.T) {
	a := hostAdd{host: linked("h1", proto.LinkConnecting, "")}
	if _, err := a.see("host.progress", hostMsg(t, proto.NewHostProgress("h1", false, proto.InstallProgress{Kind: "error", Text: "no curl"}))); err == nil || err.Error() != "can't install on box: no curl" {
		t.Fatalf("err = %v", err)
	}
}

func TestAHostAddIgnoresOtherHosts(t *testing.T) {
	a := hostAdd{host: linked("h1", proto.LinkConnecting, ""), installed: true}
	if done, err := a.see("host.update", hostMsg(t, proto.NewHostUpdate("", linked("h2", proto.LinkOnline, "")))); done || err != nil {
		t.Fatalf("other online: done=%v err=%v", done, err)
	}
	if _, err := a.see("host.progress", hostMsg(t, proto.NewHostProgress("h2", false, proto.InstallProgress{Kind: "error", Text: "x"}))); err != nil {
		t.Fatalf("other's error: %v", err)
	}
}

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
