package browser

import (
	"context"
	"encoding/json"
	"errors"
	"strings"
	"testing"
)

func TestOnlyTheChosenDesktopCanAnswer(t *testing.T) {
	var b Bridge
	d := &Desktop{}
	d.Send = func(ctx context.Context, r Request) error {
		if _, err := b.Call(ctx, "a", "browser_stop", nil); err == nil {
			t.Fatal("concurrent action")
		}
		b.Answer(&Desktop{}, r.ID, Result{Error: "wrong peer"})
		b.Answer(d, r.ID, Result{Value: json.RawMessage("{}")})
		return nil
	}
	remove := b.Connect(d)
	if _, err := b.Call(t.Context(), "a", "browser_open", nil); err != nil {
		t.Fatal(err)
	}
	remove()
	if _, err := b.Call(t.Context(), "a", "browser_open", nil); err == nil {
		t.Fatal("missing desktop")
	}
}

func TestACanceledActionHoldsTheChatUntilItsDesktopStopsOrLeaves(t *testing.T) {
	var b Bridge
	var sent []Request
	var cancel context.CancelFunc
	connect := func() (*Desktop, func()) {
		d := &Desktop{Send: func(_ context.Context, r Request) error {
			if sent = append(sent, r); r.Tool == "browser_act" {
				cancel()
			}
			return nil
		}}
		return d, b.Connect(d)
	}
	abandon := func() Request {
		t.Helper()
		sent = nil
		var ctx context.Context
		ctx, cancel = context.WithCancel(t.Context())
		if _, err := b.Call(ctx, "a", "browser_act", nil); !errors.Is(err, context.Canceled) {
			t.Fatal(err)
		}
		if len(sent) != 2 || sent[1].Tool != Cancel || sent[1].ID != sent[0].ID || sent[1].AgentID != "a" {
			t.Fatalf("the desktop was told %+v", sent)
		}
		if _, err := b.Call(t.Context(), "a", "browser_open", nil); err == nil || len(sent) != 2 {
			t.Fatalf("a second action overlapped the first: %v", err)
		}
		return sent[0]
	}
	free := func() {
		t.Helper()
		if len(b.busy) != 0 || len(b.waiting) != 0 {
			t.Fatalf("still held: %v %v", b.busy, b.waiting)
		}
	}

	d, leave := connect()
	r := abandon()
	b.Answer(&Desktop{}, r.ID, Result{Error: "wrong peer"})
	if !b.busy["a"] {
		t.Fatal("another desktop released the chat")
	}
	b.Answer(d, r.ID, Result{Error: "cancelled"})
	free()

	abandon()
	leave()
	free()
}

func TestADesktopLeavingMidRequestSaysItMayHaveTakenEffect(t *testing.T) {
	for _, closed := range []bool{true, false} {
		var b Bridge
		done := make(chan struct{})
		d := &Desktop{Done: done}
		leave := b.Connect(d)
		d.Send = func(context.Context, Request) error {
			if closed {
				close(done)
			} else {
				leave()
			}
			return nil
		}
		if _, err := b.Call(t.Context(), "a", "browser_act", nil); err == nil || !strings.Contains(err.Error(), "may still have taken effect") {
			t.Fatalf("connection closed %v: %v", closed, err)
		}
	}
}

func TestBrowserTabStaysOnItsDesktopUntilStopped(t *testing.T) {
	var b Bridge
	connect := func(name string) func() {
		d := &Desktop{}
		d.Send = func(_ context.Context, r Request) error {
			b.Answer(d, r.ID, Result{Value: json.RawMessage(name)})
			return nil
		}
		return b.Connect(d)
	}
	check := func(tool, want string) {
		t.Helper()
		got, err := b.Call(t.Context(), "a", tool, nil)
		if err != nil || string(got) != want {
			t.Fatalf("%s: %s %v", tool, got, err)
		}
	}
	defer connect("1")()
	check("browser_open", "1")
	defer connect("2")()
	check("browser_snapshot", "1")
	check("browser_open", "1")
	check("browser_stop", "1")
	check("browser_open", "2")
}
