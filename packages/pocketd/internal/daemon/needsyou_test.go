//go:build unix

package daemon

import (
	"encoding/json"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/broker"
	"pocketd/internal/statedb/dbtest"
)

// The person sees the text in the session's chat and the session waits at Needs you with its first line as activity.
func TestNeedsYouShowsTheTextInTheChatAndHoldsTheSession(t *testing.T) {
	d := newDaemon(t)
	a := d.Agents.Add("pm", "/w", "claude", nil)
	text := "Tech Lead's hand-off to PM was refused (chain_loop).\nChain: PM -> Tech Lead -> PM"
	d.NeedsYou("pm", text)

	s := a.Summary()
	if s.Status != "needsYou" {
		t.Fatalf("status %q, want needsYou", s.Status)
	}
	if s.Activity != "Tech Lead's hand-off to PM was refused (chain_loop)." {
		t.Fatalf("activity %q", s.Activity)
	}
	items, _ := a.Timeline.Page(0, 10)
	if len(items) != 1 || items[0].Kind != "notice" || items[0].Text != text {
		t.Fatalf("timeline %+v, want one notice with the whole text", items)
	}
}

// The person's next turn ends the Needs you; nothing else is needed to clear it.
func TestTheNextTurnEndsANeedsYou(t *testing.T) {
	d := newDaemon(t)
	a := d.Agents.Add("pm", "/w", "claude", nil)
	d.NeedsYou("pm", "Look at this")
	a.Working()
	if s := a.Summary().Status; s != "working" {
		t.Fatalf("status %q after the next turn started, want working", s)
	}
}

// A long first line is cut to 80 characters for the activity; the chat keeps all of it.
func TestALongNeedsYouIsCutForTheActivityOnly(t *testing.T) {
	d := newDaemon(t)
	a := d.Agents.Add("pm", "/w", "claude", nil)
	long := strings.Repeat("x", 200)
	d.NeedsYou("pm", long)
	if got := a.Summary().Activity; len([]rune(got)) != 80 {
		t.Fatalf("activity has %d runes, want 80", len([]rune(got)))
	}
	items, _ := a.Timeline.Page(0, 10)
	if len(items) != 1 || items[0].Text != long {
		t.Fatalf("the chat lost text: %+v", items)
	}
}

// A Needs you for a session that is gone is dropped without a panic.
func TestNeedsYouForAGoneSessionIsDropped(t *testing.T) {
	d := newDaemon(t)
	d.NeedsYou("no-such-agent", "anything")
}

const bashAsk = `{"hook_event_name":"PermissionRequest","session_id":"s1","permission_mode":"default","tool_name":"Bash","tool_input":{"command":"touch c.txt"}}`

const questionAsk = `{"hook_event_name":"PermissionRequest","session_id":"s1","permission_mode":"default","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which database?","options":[{"label":"Postgres"}]}]}}`

// hookAsking runs payload through member's hook and returns the hook's decision when it answers.
func hookAsking(d *Daemon, member *presence, payload string) <-chan string {
	out := make(chan string, 1)
	go func() {
		var got struct {
			HookSpecificOutput struct{ Decision json.RawMessage }
		}
		json.Unmarshal(hookFrom(d, member, payload), &got)
		out <- string(got.HookSpecificOutput.Decision)
	}()
	return out
}

func routeTo(member, root string, r Route) func(string) (Route, bool) {
	return func(agentID string) (Route, bool) {
		if agentID != member {
			return Route{}, false
		}
		r.Root = root
		return r, true
	}
}

// A member's request shows on the root "from" the member; the root waits at Needs you, the member does not.
func TestAMembersRequestShowsOnTheRootFromTheMember(t *testing.T) {
	d := newDaemon(t)
	root := d.Agents.Add("pm", "/w", "claude", nil)
	_, member := claudeIn(t, d)
	d.Route = routeTo(member.a.ID(), "pm", Route{From: "Tech Lead", Approver: botstore.Owner})
	out := hookAsking(d, member, bashAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })

	req := d.Broker.Open()[0]
	if req.AgentID != "pm" || req.FromAgentID != member.a.ID() || req.FromBot != "Tech Lead" {
		t.Fatalf("request on %q from %q (%q), want on pm from the member", req.AgentID, req.FromAgentID, req.FromBot)
	}
	if s := root.Summary(); s.Status != "needsYou" || s.Activity != "Approve Bash from Tech Lead" {
		t.Fatalf("root %s %q", s.Status, s.Activity)
	}
	if s := member.a.Summary().Status; s == "needsYou" {
		t.Fatal("the member holds the Needs you; the root should")
	}
	d.Broker.Resolve(req.RequestID, broker.Answer{Decision: "allow"})
	if got := <-out; got != `{"behavior":"allow"}` {
		t.Fatalf("decision %s", got)
	}
	if s := root.Summary().Status; s != "idle" {
		t.Fatalf("root %s after the approval, want idle as before", s)
	}
}

// A root that was on a turn goes back to working once the member's request is answered.
func TestARootOnATurnGoesBackToWorkingAfterTheApproval(t *testing.T) {
	d := newDaemon(t)
	root := d.Agents.Add("pm", "/w", "claude", nil)
	root.Working()
	_, member := claudeIn(t, d)
	d.Route = routeTo(member.a.ID(), "pm", Route{From: "QA", Approver: botstore.Owner})
	out := hookAsking(d, member, bashAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })
	d.Broker.Resolve(d.Broker.Open()[0].RequestID, broker.Answer{Decision: "deny"})
	<-out
	if s := root.Summary().Status; s != "working" {
		t.Fatalf("root %s, want working", s)
	}
}

// Two member requests on one root: the root waits until the last one is answered.
func TestTheRootWaitsUntilTheLastMemberRequestIsAnswered(t *testing.T) {
	d := newDaemon(t)
	root := d.Agents.Add("pm", "/w", "claude", nil)
	_, tl := claudeIn(t, d)
	_, qa := claudeIn(t, d)
	d.Route = func(agentID string) (Route, bool) {
		return Route{Root: "pm", From: agentID, Approver: botstore.Owner}, agentID == tl.a.ID() || agentID == qa.a.ID()
	}
	first, second := hookAsking(d, tl, bashAsk), hookAsking(d, qa, bashAsk)
	eventually(t, "two open requests", func() bool { return len(d.Broker.Open()) == 2 })
	// Open() has no fixed order, so either member may be the one answered first.
	answered := func() {
		select {
		case <-first:
			first = nil
		case <-second:
			second = nil
		}
	}
	open := d.Broker.Open()
	d.Broker.Resolve(open[0].RequestID, broker.Answer{Decision: "allow"})
	answered()
	if s := root.Summary().Status; s != "needsYou" {
		t.Fatalf("root %s with one request still open", s)
	}
	d.Broker.Resolve(open[1].RequestID, broker.Answer{Decision: "allow"})
	answered()
	if s := root.Summary().Status; s != "idle" {
		t.Fatalf("root %s after both, want idle", s)
	}
}

// A root with a request of its own open keeps waiting at Needs you after a member's is answered.
func TestARootWithItsOwnRequestOpenStaysAtNeedsYou(t *testing.T) {
	d := newDaemon(t)
	_, root := claudeIn(t, d)
	_, member := claudeIn(t, d)
	root.a.Working()
	d.Route = routeTo(member.a.ID(), root.a.ID(), Route{From: "QA", Approver: botstore.Owner})
	members := hookAsking(d, member, bashAsk)
	eventually(t, "the member's request", func() bool { return len(d.Broker.Open()) == 1 })
	asked := d.Broker.Open()[0].RequestID
	own := hookAsking(d, root, bashAsk)
	eventually(t, "the root's own request", func() bool { return len(d.Broker.Open()) == 2 })

	d.Broker.Resolve(asked, broker.Answer{Decision: "allow"})
	<-members
	if s := root.a.Summary().Status; s != "needsYou" {
		t.Fatalf("root %s with its own request open", s)
	}
	d.Broker.Resolve(d.Broker.Open()[0].RequestID, broker.Answer{Decision: "allow"})
	<-own
	if s := root.a.Summary().Status; s != "working" {
		t.Fatalf("root %s after both, want working", s)
	}
}

// A member's question stays on the member, where the orchestrator hands it to the delegator.
func TestAMembersQuestionStaysWithTheMember(t *testing.T) {
	d := newDaemon(t)
	d.Agents.Add("pm", "/w", "claude", nil)
	_, member := claudeIn(t, d)
	d.Route = routeTo(member.a.ID(), "pm", Route{From: "Designer", Approver: botstore.Owner})
	out := hookAsking(d, member, questionAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })
	req := d.Broker.Open()[0]
	if req.AgentID != member.a.ID() || req.FromAgentID != "" {
		t.Fatalf("question on %q from %q, want on the member", req.AgentID, req.FromAgentID)
	}
	d.Broker.Resolve(req.RequestID, broker.Answer{Decision: "deny"})
	<-out
}

// A run whose approver is no person on this host has no one to answer it: denied at once, nothing shown.
func TestARequestWithNoPersonToApproveItIsDenied(t *testing.T) {
	d := newDaemon(t)
	d.Agents.Add("pm", "/w", "claude", nil)
	_, member := claudeIn(t, d)
	d.Route = routeTo(member.a.ID(), "pm", Route{From: "Tech Lead", Approver: ""})
	got := <-hookAsking(d, member, bashAsk)
	var dec hookDecision
	json.Unmarshal([]byte(got), &dec)
	if dec.Behavior != "deny" || dec.Message == "" {
		t.Fatalf("decision %s, want a deny that says why", got)
	}
	if n := len(d.Broker.Open()); n != 0 {
		t.Fatalf("%d requests shown", n)
	}
}

// An unattended run's request outlives the watched deadline.
func TestAnUnattendedRunsRequestOutlivesTheWatchedDeadline(t *testing.T) {
	old := broker.Timeout
	broker.Timeout = 30 * time.Millisecond
	t.Cleanup(func() { broker.Timeout = old })
	d := newDaemon(t)
	_, run := claudeIn(t, d)
	d.Route = routeTo(run.a.ID(), run.a.ID(), Route{From: "SEO", Approver: botstore.Owner, Unattended: true})
	out := hookAsking(d, run, bashAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })
	time.Sleep(100 * time.Millisecond)
	open := d.Broker.Open()
	if len(open) != 1 {
		t.Fatal("the unattended request closed at the watched deadline")
	}
	if open[0].AgentID != run.a.ID() || open[0].FromAgentID != "" {
		t.Fatalf("a root run's own request moved: %+v", open[0])
	}
	d.Broker.Resolve(open[0].RequestID, broker.Answer{Decision: "allow"})
	<-out
}

// A root that is gone leaves the request on the member, so it is never lost.
func TestARequestWhoseRootIsGoneShowsOnTheMember(t *testing.T) {
	d := newDaemon(t)
	_, member := claudeIn(t, d)
	d.Route = routeTo(member.a.ID(), "gone", Route{From: "Tech Lead", Approver: botstore.Owner})
	out := hookAsking(d, member, bashAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })
	req := d.Broker.Open()[0]
	if req.AgentID != member.a.ID() || req.FromAgentID != "" {
		t.Fatalf("request on %q from %q", req.AgentID, req.FromAgentID)
	}
	d.Broker.Resolve(req.RequestID, broker.Answer{Decision: "deny"})
	<-out
}

// chain is a PM chat run, a Tech Lead run it delegated, a worker of that run and an automation run, bound to
// the sessions pm, tl, worker and seo.
func chain(t *testing.T) *botstore.Store {
	t.Helper()
	state := t.TempDir()
	s := botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), state, nil)
	bot := func(name, access string) botstore.Bot {
		b, err := s.CreateBot(botstore.Bot{Name: name, Access: access}, []byte("soul"), nil, 1)
		if err != nil {
			t.Fatal(err)
		}
		return b
	}
	run := func(spec botstore.RunSpec, agent string) botstore.Run {
		r, err := s.NewRun(spec, "sid-"+agent, 1)
		if err != nil {
			t.Fatal(err)
		}
		if agent != "" {
			if err := s.Bind(r.ID, "term-"+agent, agent); err != nil {
				t.Fatal(err)
			}
		}
		return r
	}
	pm, tl, seo := bot("PM", "full"), bot("Tech Lead", "full"), bot("SEO", "ask")
	root := run(botstore.RunSpec{BotID: pm.ID, Kind: botstore.KindChat, Approver: botstore.Owner}, "pm")
	child := run(botstore.RunSpec{BotID: tl.ID, Kind: botstore.KindDelegated, Parent: root.ID}, "tl")
	run(botstore.RunSpec{BotID: tl.ID, Kind: botstore.KindWorker, Parent: child.ID}, "worker")
	run(botstore.RunSpec{BotID: seo.ID, Kind: botstore.KindAutomation, Automation: "auto-1", Access: "ask", Approver: botstore.Owner}, "seo")
	unbound := run(botstore.RunSpec{BotID: pm.ID, Kind: botstore.KindChat, Approver: botstore.Owner}, "")
	run(botstore.RunSpec{BotID: tl.ID, Kind: botstore.KindDelegated, Parent: unbound.ID}, "orphan")
	return s
}

// A delegated member's request goes to the session of the run that started its chain, from the member, for the owner.
func TestAMembersRunRoutesToItsChainRoot(t *testing.T) {
	r, ok := BotRoute(chain(t))("tl")
	if !ok || r != (Route{Root: "pm", From: "Tech Lead", Approver: botstore.Owner}) {
		t.Fatalf("%+v %v", r, ok)
	}
}

// A worker's request goes to the same root, from the bot whose worker it is.
func TestAWorkerRoutesToItsChainRootFromItsBot(t *testing.T) {
	r, ok := BotRoute(chain(t))("worker")
	if !ok || r != (Route{Root: "pm", From: "Tech Lead", Approver: botstore.Owner}) {
		t.Fatalf("%+v %v", r, ok)
	}
}

// An automation run is its own root, and nobody watches it.
func TestAnAutomationRunIsItsOwnUnattendedRoot(t *testing.T) {
	r, ok := BotRoute(chain(t))("seo")
	if !ok || r != (Route{Root: "seo", From: "SEO", Approver: botstore.Owner, Unattended: true}) {
		t.Fatalf("%+v %v", r, ok)
	}
}

// A run whose root has no session shows its request on itself, still for its approver.
func TestARunWhoseRootHasNoSessionShowsOnItself(t *testing.T) {
	r, ok := BotRoute(chain(t))("orphan")
	if !ok || r != (Route{Root: "orphan", From: "Tech Lead", Approver: botstore.Owner}) {
		t.Fatalf("%+v %v", r, ok)
	}
}

// A session that is no bot's run is not routed: it asks as any session does.
func TestASessionThatIsNoBotRunIsNotRouted(t *testing.T) {
	if r, ok := BotRoute(chain(t))("plain"); ok {
		t.Fatalf("routed: %+v", r)
	}
}

type wakes struct {
	mu   sync.Mutex
	sent []string // "to|text"
}

func (w *wakes) wake(to, text string) {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.sent = append(w.sent, to+"|"+text)
}

func (w *wakes) all() []string {
	w.mu.Lock()
	defer w.mu.Unlock()
	return slices.Clone(w.sent)
}

// An automation run's question wakes the creating bot's home chat with the question; it stays open on the run.
func TestAnAutomationRunsQuestionWakesTheBotThatCreatedIt(t *testing.T) {
	d := newDaemon(t)
	_, run := claudeIn(t, d)
	var w wakes
	d.Wake = w.wake
	d.QuestionTo = func(agentID string) (string, bool) { return "writer-chat", agentID == run.a.ID() }
	out := hookAsking(d, run, questionAsk)
	eventually(t, "open question", func() bool { return len(d.Broker.Open()) == 1 })
	sent := w.all()
	if len(sent) != 1 || !strings.HasPrefix(sent[0], "writer-chat|") || !strings.Contains(sent[0], "Which database?") || !strings.Contains(sent[0], run.a.ID()) {
		t.Fatalf("wakes %q, want one to writer-chat naming the question and the run", sent)
	}
	req := d.Broker.Open()[0]
	if req.AgentID != run.a.ID() || run.a.Summary().Status != "needsYou" {
		t.Fatalf("the question left the run: on %q, run %s", req.AgentID, run.a.Summary().Status)
	}
	d.Broker.Resolve(req.RequestID, broker.Answer{Decision: "deny"})
	<-out
}

// A permission request from the same run wakes no bot: approvals reach a human only.
func TestAnAutomationRunsApprovalWakesNoBot(t *testing.T) {
	d := newDaemon(t)
	_, run := claudeIn(t, d)
	var w wakes
	d.Wake = w.wake
	d.QuestionTo = func(agentID string) (string, bool) { return "writer-chat", true }
	out := hookAsking(d, run, bashAsk)
	eventually(t, "open request", func() bool { return len(d.Broker.Open()) == 1 })
	if sent := w.all(); len(sent) != 0 {
		t.Fatalf("a bot heard an approval: %q", sent)
	}
	d.Broker.Resolve(d.Broker.Open()[0].RequestID, broker.Answer{Decision: "deny"})
	<-out
}

// questionChain adds to chain(t) a Writer bot sharing a group with SEO, owning a home chat, and a Lone bot in no
// group, plus automation runs of SEO created by each.
func questionChain(t *testing.T) (s *botstore.Store, createdBy func(string) string, home func(string) string) {
	t.Helper()
	s = chain(t)
	seo, err := s.BotByName("SEO")
	if err != nil {
		t.Fatal(err)
	}
	writer, err := s.CreateBot(botstore.Bot{Name: "Writer", Access: "ask"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	lone, err := s.CreateBot(botstore.Bot{Name: "Lone", Access: "ask"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.SetBotTerminal(writer.ID, "term-writer"); err != nil {
		t.Fatal(err)
	}
	if err := s.SetBotTerminal(lone.ID, "term-lone"); err != nil {
		t.Fatal(err)
	}
	if _, err := s.CreateGroup(botstore.Group{Name: "Marketing", Folder: "groups/marketing"}, []string{writer.ID, seo.ID}, 1); err != nil {
		t.Fatal(err)
	}
	for _, a := range []struct{ automation, agent string }{{"by-writer", "seo-w"}, {"by-lone", "seo-l"}, {"by-seo", "seo-s"}} {
		r, err := s.NewRun(botstore.RunSpec{BotID: seo.ID, Kind: botstore.KindAutomation, Automation: a.automation, Access: "ask", Approver: botstore.Owner}, "sid-"+a.agent, 1)
		if err != nil {
			t.Fatal(err)
		}
		if err := s.Bind(r.ID, "term-"+a.agent, a.agent); err != nil {
			t.Fatal(err)
		}
	}
	creators := map[string]string{"by-writer": writer.ID, "by-lone": lone.ID, "by-seo": seo.ID}
	homes := map[string]string{"term-writer": "writer-chat", "term-lone": "lone-chat"}
	return s, func(id string) string { return creators[id] }, func(term string) string { return homes[term] }
}

// The creating bot hears the question while it shares a group with the runner.
func TestTheCreatorSharingAGroupHearsTheQuestion(t *testing.T) {
	s, createdBy, home := questionChain(t)
	if to, ok := QuestionToCreator(s, createdBy, home)("seo-w"); !ok || to != "writer-chat" {
		t.Fatalf("%q %v, want writer-chat", to, ok)
	}
}

// A creator that shares no group with the runner hears nothing: the person who turned it on has it.
func TestACreatorInNoSharedGroupHearsNothing(t *testing.T) {
	s, createdBy, home := questionChain(t)
	if to, ok := QuestionToCreator(s, createdBy, home)("seo-l"); ok {
		t.Fatalf("woke %q", to)
	}
}

// A bot's own automation does not wake that bot with its own question.
func TestARunOfItsOwnAutomationWakesNoOne(t *testing.T) {
	s, createdBy, home := questionChain(t)
	if to, ok := QuestionToCreator(s, createdBy, home)("seo-s"); ok {
		t.Fatalf("woke %q", to)
	}
}

// A delegated run's question is the orchestrator's (to the delegator), never this path's.
func TestADelegatedRunsQuestionIsNotAnAutomations(t *testing.T) {
	s, createdBy, home := questionChain(t)
	if to, ok := QuestionToCreator(s, createdBy, home)("tl"); ok {
		t.Fatalf("woke %q", to)
	}
}

// AgentIn finds the live session in a terminal, and nothing in an empty one.
func TestAgentInFindsTheSessionInATerminal(t *testing.T) {
	d := newDaemon(t)
	term, pr := claudeIn(t, d)
	if got := d.AgentIn(term.Info().ID); got != pr.a.ID() {
		t.Fatalf("%q, want %q", got, pr.a.ID())
	}
	if got := d.AgentIn("no-such-terminal"); got != "" {
		t.Fatalf("%q in no terminal", got)
	}
}
