package designagent

import (
	"context"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"pocketd/internal/proto"
)

type fakeDesktop struct {
	*Desktop
	got  chan any
	done chan struct{}

	mu   sync.Mutex
	kept []any // what nextReview read past, for next to hand back first
}

func newDesktop() *fakeDesktop {
	f := &fakeDesktop{got: make(chan any, 64), done: make(chan struct{})}
	f.Desktop = &Desktop{Done: f.done, Send: func(_ context.Context, msg any) error {
		f.got <- msg
		return nil
	}}
	return f
}

func (f *fakeDesktop) next(t *testing.T) any {
	t.Helper()
	f.mu.Lock()
	if len(f.kept) > 0 {
		m := f.kept[0]
		f.kept = f.kept[1:]
		f.mu.Unlock()
		return m
	}
	f.mu.Unlock()
	select {
	case m := <-f.got:
		return m
	case <-time.After(3 * time.Second):
		t.Fatal("the desktop was sent nothing")
		return nil
	}
}

func (f *fakeDesktop) nextReview(t *testing.T) proto.DesignReview {
	t.Helper()
	var skipped []any
	for {
		m := f.next(t)
		if r, ok := m.(proto.DesignReview); ok {
			f.mu.Lock()
			f.kept = append(skipped, f.kept...)
			f.mu.Unlock()
			return r
		}
		skipped = append(skipped, m)
	}
}

func (f *fakeDesktop) quiet(t *testing.T) {
	t.Helper()
	select {
	case m := <-f.got:
		t.Fatalf("the desktop was sent %+v", m)
	case <-time.After(50 * time.Millisecond):
	}
}

const kyoto = "0194b3a0-0000-7000-8000-000000000001"

func png(t *testing.T) string {
	t.Helper()
	p := filepath.Join(t.TempDir(), "shot.png")
	if err := os.WriteFile(p, []byte("\x89PNG\r\n\x1a\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	return p
}

var both = []proto.DesignViewport{{Name: "desktop", Width: 1280, Height: 860}, {Name: "phone", Width: 390, Height: 844}}

func okResult(t *testing.T, req proto.DesignReview) proto.DesignReviewResult {
	t.Helper()
	res := proto.DesignReviewResult{Status: "ok", DesignID: req.DesignID, ContentRev: req.ContentRev}
	for _, v := range req.Viewports {
		res.Captures = append(res.Captures, proto.DesignCapture{Viewport: v, Path: png(t), PixelWidth: v.Width, PixelHeight: v.Height})
	}
	return res
}

func request() ReviewRequest {
	return ReviewRequest{AgentID: "a1", DesignID: kyoto, ContentRev: 8, Viewports: both, Targets: []string{"#hero"}}
}

func present(t *testing.T) (*Router, *fakeDesktop) {
	t.Helper()
	r := &Router{HostID: "h1", Timeout: 2 * time.Second}
	d := newDesktop()
	t.Cleanup(r.Connect(d.Desktop))
	r.Present(d.Desktop, "a1")
	return r, d
}

func TestReviewWithNoDesktopIsUnavailableNotAPass(t *testing.T) {
	r := &Router{HostID: "h1"}
	got := r.Review(t.Context(), request())
	if got.Status != proto.DesignReviewUnavailable || got.Reason != ReasonNoDesktop || len(got.Captures) != 0 {
		t.Fatalf("got %+v", got)
	}
}

func TestReviewGoesOnlyToTheDesktopPresentingTheChatsDesign(t *testing.T) {
	r := &Router{HostID: "h1"}
	other := newDesktop()
	t.Cleanup(r.Connect(other.Desktop))
	got := r.Review(t.Context(), request())
	if got.Status != proto.DesignReviewUnavailable || got.Reason != ReasonNotPresenting {
		t.Fatalf("got %+v", got)
	}
	other.quiet(t)
}

func TestReviewReturnsTheCapturesOfTheRevisionAsked(t *testing.T) {
	r, d := present(t)
	go func() {
		req := d.nextReview(t)
		r.Answer(d.Desktop, req.ID, okResult(t, req))
	}()
	got := r.Review(t.Context(), request())
	if got.Status != proto.DesignReviewOK || got.ContentRev != 8 || len(got.Captures) != 2 {
		t.Fatalf("got %+v", got)
	}
}

func TestReviewAnswerForAnotherRevisionOrDesignIsNeverAPass(t *testing.T) {
	for name, mutate := range map[string]func(*proto.DesignReviewResult){
		"another revision":   func(res *proto.DesignReviewResult) { res.ContentRev = 7 },
		"another design":     func(res *proto.DesignReviewResult) { res.DesignID = "0194b3a0-0000-7000-8000-000000000002" },
		"a missing viewport": func(res *proto.DesignReviewResult) { res.Captures = res.Captures[:1] },
		"a file that isn't there": func(res *proto.DesignReviewResult) {
			res.Captures[0].Path = filepath.Join(t.TempDir(), "gone.png")
		},
		"a file that isn't a png": func(res *proto.DesignReviewResult) {
			p := filepath.Join(t.TempDir(), "x.txt")
			os.WriteFile(p, []byte("x"), 0o600)
			res.Captures[0].Path = p
		},
	} {
		t.Run(name, func(t *testing.T) {
			r, d := present(t)
			go func() {
				req := d.nextReview(t)
				res := okResult(t, req)
				mutate(&res)
				r.Answer(d.Desktop, req.ID, res)
			}()
			got := r.Review(t.Context(), request())
			if got.Status == proto.DesignReviewOK || len(got.Captures) != 0 {
				t.Fatalf("got %+v", got)
			}
		})
	}
}

func TestReviewTheDesktopSaysIsStaleOrUnavailableIsReportedAsThat(t *testing.T) {
	r, d := present(t)
	go func() {
		req := d.nextReview(t)
		r.Answer(d.Desktop, req.ID, proto.DesignReviewResult{Status: "stale", DesignID: req.DesignID, ContentRev: 9})
		req = d.nextReview(t)
		r.Answer(d.Desktop, req.ID, proto.DesignReviewResult{Status: "unavailable", DesignID: req.DesignID, ContentRev: 8, Reason: "The pane is closed"})
	}()
	if got := r.Review(t.Context(), request()); got.Status != proto.DesignReviewStale || got.ContentRev != 9 {
		t.Fatalf("stale: %+v", got)
	}
	if got := r.Review(t.Context(), request()); got.Status != proto.DesignReviewUnavailable || got.Reason != ReasonDeclined || got.Message != "The pane is closed" {
		t.Fatalf("unavailable: %+v", got)
	}
}

func TestReviewNobodyAnswersTimesOutAndTellsTheDesktopToStop(t *testing.T) {
	r, d := present(t)
	r.Timeout = 50 * time.Millisecond
	got := r.Review(t.Context(), request())
	if got.Status != proto.DesignReviewUnavailable || got.Reason != ReasonTimeout {
		t.Fatalf("got %+v", got)
	}
	req := d.nextReview(t)
	if c, ok := d.next(t).(proto.DesignReviewCancel); !ok || c.ID != req.ID {
		t.Fatalf("no cancel for %s", req.ID)
	}
	r.Answer(d.Desktop, req.ID, okResult(t, req))
	if n := r.pending(); n != 0 {
		t.Fatalf("%d reviews still pending", n)
	}
}

func TestReviewTheCallerGivesUpOnIsCancelled(t *testing.T) {
	r, d := present(t)
	ctx, cancel := context.WithCancel(t.Context())
	done := make(chan Review, 1)
	go func() { done <- r.Review(ctx, request()) }()
	req := d.nextReview(t)
	cancel()
	got := <-done
	if got.Status != proto.DesignReviewUnavailable || got.Reason != ReasonCancelled {
		t.Fatalf("got %+v", got)
	}
	if c, ok := d.next(t).(proto.DesignReviewCancel); !ok || c.ID != req.ID {
		t.Fatalf("no cancel for %s", req.ID)
	}
	if r.isBusy("a1") {
		t.Fatal("the chat is still busy")
	}
}

func TestReviewTheDesktopDisconnectsFromIsUnavailable(t *testing.T) {
	r, d := present(t)
	done := make(chan Review, 1)
	go func() { done <- r.Review(t.Context(), request()) }()
	d.nextReview(t)
	close(d.done)
	if got := <-done; got.Reason != ReasonDisconnected || got.Status != proto.DesignReviewUnavailable {
		t.Fatalf("got %+v", got)
	}
}

func TestReviewIsNotAnsweredByAnotherConnection(t *testing.T) {
	r, d := present(t)
	other := newDesktop()
	t.Cleanup(r.Connect(other.Desktop))
	done := make(chan Review, 1)
	go func() { done <- r.Review(t.Context(), request()) }()
	req := d.nextReview(t)
	r.Answer(other.Desktop, req.ID, okResult(t, req))
	select {
	case got := <-done:
		t.Fatalf("a stranger's answer settled it: %+v", got)
	case <-time.After(50 * time.Millisecond):
	}
	r.Answer(d.Desktop, req.ID, okResult(t, req))
	if got := <-done; got.Status != proto.DesignReviewOK {
		t.Fatalf("got %+v", got)
	}
}

func TestOnlyOneReviewPerChatAtATime(t *testing.T) {
	r, d := present(t)
	done := make(chan Review, 1)
	go func() { done <- r.Review(t.Context(), request()) }()
	req := d.nextReview(t)
	if got := r.Review(t.Context(), request()); got.Reason != ReasonBusy {
		t.Fatalf("second review: %+v", got)
	}
	r.Answer(d.Desktop, req.ID, okResult(t, req))
	<-done
}

func TestPresenceEndsWithTheConnection(t *testing.T) {
	r := &Router{HostID: "h1"}
	d := newDesktop()
	stop := r.Connect(d.Desktop)
	r.Present(d.Desktop, "a1")
	stop()
	if got := r.Review(t.Context(), request()); got.Reason != ReasonNoDesktop {
		t.Fatalf("got %+v", got)
	}
}

func TestActivityGoesToThePresentingDesktopInOrderAndEndsWithTheOperation(t *testing.T) {
	r, d := present(t)
	bystander := newDesktop()
	t.Cleanup(r.Connect(bystander.Desktop))
	op := r.Start("a1", kyoto, 8)
	op.Emit(proto.DesignPhaseInspect, "#hero", 8)
	op.Emit(proto.DesignPhaseSaved, "", 9)
	op.Emit(proto.DesignPhaseDone, "", 9)
	op.Emit(proto.DesignPhaseDone, "", 9)
	op.Emit(proto.DesignPhaseFailed, "", 9)
	var phases []string
	for range 3 {
		ev := d.next(t).(proto.DesignActivity)
		if ev.HostID != "h1" || ev.AgentID != "a1" || ev.DesignID != kyoto || ev.OperationID != op.ID() || ev.Seq != len(phases)+1 {
			t.Fatalf("event %+v", ev)
		}
		phases = append(phases, ev.Phase)
	}
	if phases[0] != "inspect" || phases[1] != "saved" || phases[2] != "done" {
		t.Fatalf("phases %v", phases)
	}
	d.quiet(t)
	bystander.quiet(t)
}

func TestActivityForAChatNobodyPresentsIsNotSentAnywhere(t *testing.T) {
	r := &Router{HostID: "h1"}
	d := newDesktop()
	t.Cleanup(r.Connect(d.Desktop))
	r.Start("a1", kyoto, 8).Emit(proto.DesignPhaseInspect, "", 8)
	d.quiet(t)
}

func TestActivityRefusesABadTargetButStillShowsTheOperation(t *testing.T) {
	r, d := present(t)
	r.Start("a1", kyoto, 8).Emit(proto.DesignPhaseInspect, "a\nb", 8)
	ev := d.next(t).(proto.DesignActivity)
	if ev.Target != nil {
		t.Fatalf("target %+v", ev.Target)
	}
}

func TestAGateDropsAnOlderSeqAnythingAfterTheEndAndAnOldOperation(t *testing.T) {
	var g Gate
	ev := func(op string, seq int, phase string) proto.DesignActivity {
		return proto.NewDesignActivity("h", kyoto, 1, "a1", op, seq, phase, "")
	}
	g.Begin("a1", "op1")
	for _, tc := range []struct {
		ev   proto.DesignActivity
		want bool
		why  string
	}{
		{ev("op1", 1, "inspect"), true, "first"},
		{ev("op1", 3, "saved"), true, "a later one"},
		{ev("op1", 2, "edit"), false, "older than the last seen"},
		{ev("op1", 3, "edit"), false, "the same seq twice"},
		{ev("op9", 4, "inspect"), false, "an operation never begun"},
		{ev("op1", 4, "done"), true, "the end"},
		{ev("op1", 5, "edit"), false, "after the end"},
		{ev("op1", 6, "done"), false, "a second end"},
	} {
		if got := g.Admit(tc.ev); got != tc.want {
			t.Errorf("%s: admitted %v, want %v", tc.why, got, tc.want)
		}
	}
	g.Begin("a1", "op2")
	if g.Admit(ev("op1", 7, "inspect")) {
		t.Error("an operation another one replaced was admitted")
	}
	if !g.Admit(ev("op2", 1, "inspect")) {
		t.Error("the new operation was refused")
	}
	if g.Admit(proto.NewDesignActivity("h", kyoto, 1, "a2", "op2", 2, "edit", "")) {
		t.Error("another chat's operation shared an id")
	}
}

// activity is the activity events the desktop was sent, up to the one that ends the operation.
func (f *fakeDesktop) activity(t *testing.T) (events []proto.DesignActivity) {
	t.Helper()
	for {
		if a, ok := f.next(t).(proto.DesignActivity); ok {
			events = append(events, a)
			if proto.DesignPhaseEnds(a.Phase) {
				return events
			}
		}
	}
}
