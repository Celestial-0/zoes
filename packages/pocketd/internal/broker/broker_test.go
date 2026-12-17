package broker

import (
	"context"
	"encoding/json"
	"strconv"
	"strings"
	"testing"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proto"
)

func ask(b *Broker, ctx context.Context, agentID, key string) <-chan string {
	out := make(chan string, 1)
	go func() {
		out <- b.Ask(ctx, proto.PermissionRequest{AgentID: agentID, ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "ls"}}, key).Decision
	}()
	return out
}

func waitOpen(t *testing.T, b *Broker, n int) []proto.PermissionRequest {
	t.Helper()
	for range 100 {
		if open := b.Open(); len(open) == n {
			return open
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatalf("want %d open", n)
	return nil
}

func types(ch <-chan []byte) []string {
	var out []string
	for {
		select {
		case raw := <-ch:
			var m struct{ Type, Decision string }
			json.Unmarshal(raw, &m)
			out = append(out, m.Type+":"+m.Decision)
		default:
			return out
		}
	}
}

func TestPhoneAnswers(t *testing.T) {
	h := hub.New()
	msgs, _ := h.Subscribe()
	b := New(h)
	got := ask(b, context.Background(), "a1", "k")
	req := waitOpen(t, b, 1)[0]
	if !b.Resolve(req.RequestID, Answer{Decision: "allow"}) || <-got != "allow" {
		t.Fatal("not allowed")
	}
	if b.Resolve(req.RequestID, Answer{Decision: "deny"}) {
		t.Fatal("resolved twice")
	}
	if ts := types(msgs); len(ts) != 2 || ts[0] != "permission.request:" || ts[1] != "permission.resolved:allow" {
		t.Fatal(ts)
	}
}

func TestDesktopAnswersFirst(t *testing.T) {
	b := New(hub.New())
	got := ask(b, context.Background(), "a1", "k")
	waitOpen(t, b, 1)
	b.Dismiss("other", "allow")
	waitOpen(t, b, 1)
	b.Dismiss("k", "allow")
	if d := <-got; d != "" {
		t.Fatalf("got %q", d)
	}
	waitOpen(t, b, 0)
}

func TestHookGoneClosesRequest(t *testing.T) {
	b := New(hub.New())
	ctx, cancel := context.WithCancel(context.Background())
	got := ask(b, ctx, "a1", "k")
	waitOpen(t, b, 1)
	cancel()
	if <-got != "" {
		t.Fatal("want empty")
	}
	waitOpen(t, b, 0)
}

func TestTimeoutDenies(t *testing.T) {
	Timeout = 20 * time.Millisecond
	defer func() { Timeout = 10 * time.Minute }()
	b := New(hub.New())
	if d := <-ask(b, context.Background(), "a1", "k"); d != "deny" {
		t.Fatal(d)
	}
}

func TestDenyAllForClosedAgent(t *testing.T) {
	b := New(hub.New())
	mine := ask(b, context.Background(), "a1", "k1")
	other := ask(b, context.Background(), "a2", "k2")
	waitOpen(t, b, 2)
	b.DenyAll("a1")
	if <-mine != "deny" {
		t.Fatal("a1 not denied")
	}
	if len(waitOpen(t, b, 1)) != 1 {
		t.Fatal()
	}
	b.DenyAll("a2")
	<-other
}

// newest returns the request in open that isn't in seen, and records it.
func newest(t *testing.T, open []proto.PermissionRequest, seen map[string]bool) string {
	t.Helper()
	for _, r := range open {
		if !seen[r.RequestID] {
			seen[r.RequestID] = true
			return r.RequestID
		}
	}
	t.Fatal("no new request")
	return ""
}

func TestOpenInCreationOrder(t *testing.T) {
	b := New(hub.New())
	var answers []<-chan string
	var ids []string
	seen := map[string]bool{}
	for n := range 20 {
		answers = append(answers, ask(b, context.Background(), "a1", strconv.Itoa(n)))
		ids = append(ids, newest(t, waitOpen(t, b, n+1), seen))
	}
	for n, req := range b.Open() {
		if req.RequestID != ids[n] {
			t.Fatalf("%d: %s", n, req.RequestID)
		}
	}
	b.DenyAll("a1")
	for _, a := range answers {
		<-a
	}
}

func TestRequestIDsCantBeGuessed(t *testing.T) {
	b := New(hub.New())
	first, second := ask(b, context.Background(), "a1", "k"), ask(b, context.Background(), "a1", "k")
	open := waitOpen(t, b, 2)
	for _, r := range open {
		if len(r.RequestID) != 32 || strings.Trim(r.RequestID, "0123456789abcdef") != "" {
			t.Fatalf("%q", r.RequestID)
		}
	}
	if open[0].RequestID == open[1].RequestID {
		t.Fatal("repeated id")
	}
	b.DenyAll("a1")
	<-first
	<-second
}

func TestDismissTakesOldestOfIdenticalRequests(t *testing.T) {
	b := New(hub.New())
	seen := map[string]bool{}
	first := ask(b, context.Background(), "a1", "k")
	newest(t, waitOpen(t, b, 1), seen)
	second := ask(b, context.Background(), "a1", "k")
	secondID := newest(t, waitOpen(t, b, 2), seen)
	b.Dismiss("k", "allow")
	if d := <-first; d != "" {
		t.Fatalf("got %q", d)
	}
	if open := waitOpen(t, b, 1); open[0].RequestID != secondID {
		t.Fatal(open[0].RequestID)
	}
	b.DenyAll("a1")
	<-second
}

func TestResolveWinsOverHookGone(t *testing.T) {
	for range 500 {
		b := New(hub.New())
		ctx, cancel := context.WithCancel(context.Background())
		got := ask(b, ctx, "a1", "k")
		var id string
		for id == "" {
			if open := b.Open(); len(open) == 1 {
				id = open[0].RequestID
			}
		}
		cancel()
		if b.Resolve(id, Answer{Decision: "allow"}) {
			if d := <-got; d != "allow" {
				t.Fatalf("resolved allow, Ask returned %q", d)
			}
		} else {
			<-got
		}
	}
}

func TestRequestPublishedBeforeVisible(t *testing.T) {
	for range 500 {
		h := hub.New()
		msgs, _ := h.Subscribe()
		b := New(h)
		got := ask(b, context.Background(), "a1", "k")
		for len(b.Open()) == 0 {
		}
		if ts := types(msgs); len(ts) != 1 || ts[0] != "permission.request:" {
			t.Fatalf("open before published: %v", ts)
		}
		b.DenyAll("a1")
		<-got
	}
}

func TestOnAskSeesEachRequestOnceItIsOpen(t *testing.T) {
	b := New(hub.New())
	seen := make(chan proto.PermissionRequest, 1)
	b.OnAsk = func(req proto.PermissionRequest) { seen <- req }
	ask(b, context.Background(), "a1", "k")
	req := <-seen
	if open := b.Open(); req.RequestID == "" || req.AgentID != "a1" || len(open) != 1 || open[0].RequestID != req.RequestID {
		t.Fatalf("%+v %+v", req, open)
	}
}

// askAs opens a request that showRoot shows and fromAgent asked, with its own deadline.
func askAs(b *Broker, showRoot, fromAgent string, timeout time.Duration) <-chan string {
	out := make(chan string, 1)
	go func() {
		req := proto.PermissionRequest{AgentID: showRoot, FromAgentID: fromAgent, ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "ls"}}
		out <- b.AskFor(context.Background(), req, "k", timeout).Decision
	}()
	return out
}

// An unattended run's request outlives the attended deadline and can still be answered.
func TestARequestWithItsOwnDeadlineOutlivesTheAttendedOne(t *testing.T) {
	old := Timeout
	Timeout = 20 * time.Millisecond
	t.Cleanup(func() { Timeout = old })
	b := New(hub.New())
	got := askAs(b, "pm", "", time.Minute)
	open := waitOpen(t, b, 1)
	time.Sleep(60 * time.Millisecond)
	if len(b.Open()) != 1 {
		t.Fatal("the request closed at the attended deadline")
	}
	b.Resolve(open[0].RequestID, Answer{Decision: "allow"})
	if d := <-got; d != "allow" {
		t.Fatalf("decision %q, want allow", d)
	}
}

// When its own deadline passes the request is denied, never allowed.
func TestARequestPastItsOwnDeadlineIsDenied(t *testing.T) {
	b := New(hub.New())
	if d := <-askAs(b, "pm", "", 30*time.Millisecond); d != "deny" {
		t.Fatalf("decision %q, want deny", d)
	}
	if n := len(b.Open()); n != 0 {
		t.Fatalf("%d still open", n)
	}
}

// A member that ends takes back the request it asked, though it shows on the chain root.
func TestDenyAllDeniesWhatAMemberAskedOnTheRoot(t *testing.T) {
	b := New(hub.New())
	got := askAs(b, "pm", "tech-lead", time.Minute)
	waitOpen(t, b, 1)
	b.DenyAll("tech-lead")
	if d := <-got; d != "deny" {
		t.Fatalf("decision %q, want deny", d)
	}
}

// The root that ends denies what shows on it too, as before.
func TestDenyAllOfTheRootDeniesWhatShowsOnIt(t *testing.T) {
	b := New(hub.New())
	got := askAs(b, "pm", "tech-lead", time.Minute)
	waitOpen(t, b, 1)
	b.DenyAll("pm")
	if d := <-got; d != "deny" {
		t.Fatalf("decision %q, want deny", d)
	}
}

// A session unrelated to the request leaves it open.
func TestDenyAllLeavesOtherSessionsRequestsOpen(t *testing.T) {
	b := New(hub.New())
	askAs(b, "pm", "tech-lead", time.Minute)
	waitOpen(t, b, 1)
	b.DenyAll("designer")
	if n := len(b.Open()); n != 1 {
		t.Fatalf("%d open, want 1", n)
	}
}

// The asker of a routed request is the member; of any other request, the session it shows on.
func TestTheAskerOfARoutedRequestIsTheMember(t *testing.T) {
	if got := Asker(proto.PermissionRequest{AgentID: "pm", FromAgentID: "tech-lead"}); got != "tech-lead" {
		t.Fatalf("routed: %q", got)
	}
	if got := Asker(proto.PermissionRequest{AgentID: "pm"}); got != "pm" {
		t.Fatalf("plain: %q", got)
	}
}
