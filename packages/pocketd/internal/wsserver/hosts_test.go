package wsserver

import (
	"testing"

	"pocketd/internal/hosts"
)

func TestAnOnlineHostsPreviewPortReachesTheWire(t *testing.T) {
	online := hosts.Entry{Host: hosts.Host{ID: "devbox"}, Link: hosts.Link{State: hosts.StateOnline, Preview: 41234}}
	if got := wireHost(online).Preview; got != 41234 {
		t.Fatalf("got %d", got)
	}
	if got := wireHost(hosts.Entry{Host: hosts.Host{ID: "devbox"}, Link: hosts.Link{State: hosts.StateRetrying, Failure: hosts.FailDropped}}).Preview; got != 0 {
		t.Fatalf("a retrying host has preview %d", got)
	}
}
