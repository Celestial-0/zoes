package orch

import (
	"encoding/json"
	"fmt"
	"slices"
	"strings"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// A task's bot id survives closing and reopening orchestrator.db, beside the role an older task kept.
func TestADelegationKeepsTheBotItRunsAsAcrossAReopen(t *testing.T) {
	dir := t.TempDir()
	s, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	want := Delegation{TaskID: "task-1", ParentID: "p", Title: "Test the login form", Agent: "claude", Brief: "Test it", Isolation: "worktree", Mode: "async",
		Status: TaskQueued, Access: "auto", CompletionWake: "settled_only", Delivery: DeliverNone, Bot: "QA", BotID: "bot_qa", CreatedAt: 1}
	if err := s.Tx(func(tx *Tx) error { return putDelegation(tx, want) }); err != nil {
		t.Fatal(err)
	}
	s.Close()
	s, err = Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	ts, err := s.Delegations(`task_id = ?`, "task-1")
	if err != nil || len(ts) != 1 || ts[0].BotID != "bot_qa" || ts[0].Bot != "QA" {
		t.Fatalf("stored %+v, %v", ts, err)
	}
}

// A task written with no bot id, as every task before 009 was, reads as no bot's.
func TestATaskThatIsNoBotsReadsAnEmptyBotID(t *testing.T) {
	s := openTest(t)
	d := Delegation{TaskID: "task-2", ParentID: "p", Title: "t", Agent: "codex", Brief: "b", Isolation: "shared", Mode: "async",
		Status: TaskQueued, Access: "auto", CompletionWake: "settled_only", Delivery: DeliverNone, CreatedAt: 1}
	if err := s.Tx(func(tx *Tx) error { return putDelegation(tx, d) }); err != nil {
		t.Fatal(err)
	}
	var raw string
	if err := s.Tx(func(tx *Tx) error {
		return tx.QueryRow(`SELECT bot_id FROM delegations WHERE task_id = 'task-2'`).Scan(&raw)
	}); err != nil || raw != "" {
		t.Fatalf("bot_id = %q, %v", raw, err)
	}
}

// botState is a PM bot's session mid-turn whose run sits depth hops below its chain's root. Its Home chat runs in the
// bot's own folder, and its project (where its workers go) comes with the hop.
func botState(depth int, chain ...string) State {
	st := parentState("working", 0)
	st.Session.Bot = "pm"
	st.Session.Project, st.Session.Cwd = "/state/bots/bot_pm", "/state/bots/bot_pm"
	st.Target = agents("claude")
	st.Hop = Hop{Caller: &botstore.Run{ID: "run_pm", BotID: chain[len(chain)-1], Kind: botstore.KindChat, Chain: chain, Depth: depth},
		Root: "root-agent", Project: "/work/site"}
	return st
}

// A hand-off to any bot on the host, in a group with the caller or not, goes to that bot's Home chat: no new session,
// no access stepped down from the caller's, and a turn that names who sent it.
func TestAHandOffToABotOutsideTheCallersGroupsGoesToItsHomeChat(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Hop.Target, st.Hop.From = "bot_seo", "PM"
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Audit the landing page", Title: "Audit", Bot: "SEO"}))
	if err != nil {
		t.Fatal(err)
	}
	got := d.Delegations[0]
	if got.BotID != "bot_seo" || !got.Home() || got.Status != TaskStarting || got.Access != "" {
		t.Errorf("task = %+v, want a Home hand-off to bot_seo in the bot's own mode", got)
	}
	if len(d.Effects) != 1 || d.Effects[0].Kind != EffHandoff {
		t.Fatalf("effects = %+v, want one %s", d.Effects, EffHandoff)
	}
	var p HandoffPayload
	json.Unmarshal(d.Effects[0].Payload, &p)
	if p.BotID != "bot_seo" || p.Parent != "p" || p.TaskID != got.TaskID || !strings.Contains(p.Brief, "Hand-off from PM") || !strings.Contains(p.Brief, "Audit the landing page") {
		t.Errorf("hand-off = %+v", p)
	}
}

// A session that is no bot hands work to a bot the same way, even past the session depth plain children keep.
func TestASessionThatIsNoBotHandsWorkToABot(t *testing.T) {
	st := parentState("working", 3)
	st.Target = agents("claude")
	st.Hop = Hop{Target: "bot_qa"}
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the form", Bot: "QA"}))
	if err != nil || !d.Delegations[0].Home() || d.Effects[0].Kind != EffHandoff {
		t.Fatalf("a plain session's hand-off: %+v, %v", d.Delegations, err)
	}
}

// Depth is recorded on the task and never capped: one below the hand-off whose turn the caller is in.
func TestAHandOffRecordsItsDepthWithNoCap(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Hop.Target = "bot_qa"
	st.HandedDepth = 41
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "QA"}))
	if err != nil || d.Delegations[0].Depth != 42 {
		t.Fatalf("depth = %+v, %v; want 42 and no refusal", d.Delegations, err)
	}
	st.HandedDepth = 0
	st.Session.Depth = 2
	if d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "QA"})); err != nil || d.Delegations[0].Depth != 3 {
		t.Fatalf("a turn that is no hand-off's: %+v, %v; want the session's depth + 1", d.Delegations, err)
	}
}

// The Home chat it found is no child of the caller: no lineage, and the hand-off's turn goes to it as a message
// that queues behind a busy turn. A task cancelled while the Home opened sends nothing and closes nothing.
func TestAHandOffThatFoundItsHomeSendsItTheTurnAndWritesNoLineage(t *testing.T) {
	task := Delegation{TaskID: "task_1", ParentID: "p", BotID: "bot_qa", Isolation: IsolationHome, Status: TaskStarting}
	st := parentState("working", 0)
	st.Task = &task
	d, err := decide(st, NewCommand("c", CmdDelegateStarted, "p", TaskPayload{TaskID: "task_1", ChildID: "home-qa", Brief: "Hand-off from PM"}))
	if err != nil {
		t.Fatal(err)
	}
	if len(d.Lineage) != 0 || len(d.Effects) != 0 || d.Delegations[0].ChildID != "home-qa" || d.Delegations[0].Status != TaskWorking {
		t.Fatalf("decision = %+v", d)
	}
	var p SendPayload
	json.Unmarshal(d.Follow[0].Payload, &p)
	if f := d.Follow[0]; f.Kind != CmdMessageSend || f.Session != "home-qa" || p.Origin != OriginHandoff || p.Text != "Hand-off from PM" || len(p.Refs) != 1 || p.Refs[0] != "task_1" {
		t.Fatalf("follow = %+v %+v", d.Follow[0], p)
	}
	task.Status = TaskCancelled
	if d, err := decide(st, NewCommand("c2", CmdDelegateStarted, "p", TaskPayload{TaskID: "task_1", ChildID: "home-qa"})); err != nil || len(d.Effects) != 0 || len(d.Follow) != 0 || len(d.Lineage) != 0 {
		t.Fatalf("a hand-off cancelled meanwhile: %+v, %v", d, err)
	}
}

// task_cancel on a hand-off marks the task: the Home chat's turn is never interrupted, and only a hand-off still
// queued there is withdrawn.
func TestCancellingAHandOffDoesNotInterruptTheHomeChat(t *testing.T) {
	task := Delegation{TaskID: "task_1", ParentID: "p", ChildID: "home-qa", BotID: "bot_qa", Isolation: IsolationHome, Status: TaskWorking}
	st := parentState("working", 0)
	st.Task, st.Subtree = &task, []Delegation{task}
	d, err := decide(st, NewCommand("c", CmdDelegateCancel, "p", TaskPayload{TaskID: "task_1"}))
	if err != nil {
		t.Fatal(err)
	}
	if hasEffect(d, EffInterrupt) || hasEffect(d, EffClose) || d.Delegations[0].Status != TaskCancelled {
		t.Fatalf("decision = %+v", d)
	}
	if f := d.Follow[0]; f.Kind != CmdQueueCancelRefs || f.Session != "home-qa" {
		t.Fatalf("follow = %+v, want the queued hand-off withdrawn", f)
	}
}

// A hand-off the bot's pause held is withdrawn as one still queued is, so waking the bot sends nothing cancelled. What a
// Stop held, what another task queued and what is already on its way stay.
func TestCancellingAHandOffWithdrawsThePromptAPauseHolds(t *testing.T) {
	st := parentState("done", 0)
	st.Queue = []QueueEntry{
		{ID: "paused", Text: "Test it", State: EntryHeld, Refs: []string{"task_1", RefPaused}},
		{ID: "pending", Text: "Test it", State: EntryPending, Refs: []string{"task_1"}},
		{ID: "other", Text: "Check the copy", State: EntryHeld, Refs: []string{"task_2", RefPaused}},
		{ID: "stopped", Text: "Test it", State: EntryHeld, Refs: []string{"task_1"}},
		{ID: "sending", Text: "Test it", State: EntrySending, Refs: []string{"task_1"}},
	}
	d, err := decide(st, NewCommand("c", CmdQueueCancelRefs, "p", EntryPayload{Ref: "task_1"}))
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, e := range d.Queue {
		got = append(got, e.ID+" "+e.State)
	}
	if want := []string{"paused " + EntryCancelled, "pending " + EntryCancelled}; !slices.Equal(got, want) {
		t.Fatalf("withdrew %q, want %q", got, want)
	}
}

// With no member named (or the old "dev" role), a bot starts a worker: a child with no bot id of its own.
func TestABotThatNamesNoMemberStartsAWorker(t *testing.T) {
	for _, name := range []string{"", "dev"} {
		d, err := decide(botState(0, "bot_pm"), NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Build task 1", Bot: name}))
		if err != nil {
			t.Fatalf("bot %q: %v", name, err)
		}
		if p := launchPayload(t, d.Effects[0]); p.BotID != "" || d.Delegations[0].BotID != "" || p.Agent != "claude" {
			t.Errorf("bot %q: launch %+v", name, p)
		}
	}
}

// Every refusal of the chain check (a worker handing on, a paused bot, the caller itself, an unknown name) fails the
// call with its own code, names the target, and launches nothing.
func TestAHopTheChainCheckRefusesFailsWithItsCode(t *testing.T) {
	for _, code := range []string{botstore.CodeChainTooDeep, botstore.CodeBotPaused, botstore.CodeSelfHandoff, botstore.CodeUnknownBot} {
		st := botState(1, "bot_pm", "bot_tl")
		st.Hop.Err = &botstore.HopError{Code: code, From: "Tech lead", To: "PM"}
		d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "PM"}))
		if f := AsFailure(err); err == nil || f.Code != code || !strings.Contains(f.Message, "PM") || len(d.Effects) != 0 {
			t.Errorf("%s: %v, effects %d", code, err, len(d.Effects))
		}
	}
}

// A session that is a bot but has no run record hands nothing on: no worker, no member (fail closed).
func TestABotSessionWithNoRunRecordHandsNothingOn(t *testing.T) {
	st := parentState("working", 0)
	st.Session.Bot = "pm"
	st.Target = agents("claude")
	for _, name := range []string{"", "dev", "QA"} {
		if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: name})); AsFailure(err) == nil || AsFailure(err).Code != CodeForbidden {
			t.Errorf("bot %q: %v, want forbidden", name, err)
		}
	}
}

// A session that is no bot on a host with no bot store names no bot; "dev" still starts a plain child for one release.
func TestASessionThatIsNoBotNamesNoBotWhereThereAreNone(t *testing.T) {
	st := parentState("working", 0)
	st.Target = agents("claude")
	if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "QA"})); AsFailure(err) == nil || AsFailure(err).Code != botstore.CodeUnknownBot {
		t.Fatalf("a plain session naming QA: %v", err)
	}
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "dev"}))
	if err != nil || launchPayload(t, d.Effects[0]).BotID != "" {
		t.Fatalf("a plain session's dev: %v", err)
	}
}

// A bot's workers run on the harnesses its owner allows, beside its Home chat: on the computer the bot runs on, as
// the bot, whatever environment it names.
func TestABotsWorkersRunOnAllowedHarnessesWhereTheBotRuns(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Target = agents("codex")
	if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "codex", Brief: "x"})); AsFailure(err) == nil || AsFailure(err).Code != CodeInvalid {
		t.Errorf("a bot's worker on codex: %v", err)
	}
	st = botState(0, "bot_pm")
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Environment: "devbox", HostProject: "/srv/app"}))
	if err != nil {
		t.Fatalf("a bot's worker naming a host: %v", err)
	}
	if p := launchPayload(t, d.Effects[0]); p.Env != "" || p.Project != "/work/site" {
		t.Errorf("launch = %+v, want it beside the bot in its project", p)
	}
}

// A hand-off to a bot opens it where it runs, so an environment named with it changes nothing.
func TestAHandOffNamingAHostGoesToTheBotWhereItRuns(t *testing.T) {
	st := parentState("working", 0)
	st.Target = agents("claude")
	st.Hop = Hop{Target: "bot_qa"}
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Environment: "devbox"}))
	if err != nil {
		t.Fatal(err)
	}
	if got := d.Delegations[0]; got.Environment != "" || got.BotID != "bot_qa" || d.Effects[0].Kind != EffHandoff {
		t.Errorf("task = %+v, effects %+v", got, d.Effects)
	}
}

// A bot's hand-offs are not capped by the three session levels plain sessions keep.
func TestABotChainIsNotCappedBySessionDepth(t *testing.T) {
	st := botState(3, "bot_a", "bot_b", "bot_c", "bot_pm")
	st.Session.Depth = 3
	st.Hop.Target = "bot_qa"
	if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "QA"})); err != nil {
		t.Fatalf("a bot three sessions deep: %v", err)
	}
	plain := parentState("working", 3)
	plain.Target = agents("claude")
	if _, err := decide(plain, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x"})); AsFailure(err) == nil || AsFailure(err).Code != CodeDepthExceeded {
		t.Fatalf("a plain session three deep: %v", err)
	}
}

// A bot in no project must name the repo, and the task then runs there, also when it is launched later. The folder its
// Home chat runs in is no project, so it never stands in for one.
func TestABotInNoProjectNamesTheRepo(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Hop.Project = ""
	if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x"})); AsFailure(err) == nil || AsFailure(err).Code != CodeInvalid || !strings.Contains(AsFailure(err).Message, "project") {
		t.Fatalf("a bot in no project naming none: %v", err)
	}
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Project: "/work/site"}))
	if err != nil {
		t.Fatal(err)
	}
	if got := d.Delegations[0]; got.HostProject != "/work/site" || got.Isolation != "worktree" {
		t.Errorf("task = %+v", got)
	}
	if p := launchPayload(t, launchEffect(d.Delegations[0], *st.Session, true)); p.Project != "/work/site" || p.Cwd != "" || p.Checkout != "worktree" {
		t.Errorf("launch = %+v", p)
	}
}

// A bot that names no project sends its worker to its own project, not to the folder its Home chat runs in, and the
// task records it, so a worker launched later from the queue goes to the same repo.
func TestABotsWorkerGoesToTheBotsProjectNotTheFolderItsChatRunsIn(t *testing.T) {
	st := botState(0, "bot_pm")
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Build the form"}))
	if err != nil {
		t.Fatal(err)
	}
	if got := d.Delegations[0]; got.HostProject != "/work/site" || got.Isolation != "worktree" {
		t.Fatalf("task = %+v, want the bot's project and its own worktree", got)
	}
	if p := launchPayload(t, d.Effects[0]); p.Project != "/work/site" || p.Cwd != "" || p.Checkout != "worktree" {
		t.Fatalf("launch = %+v, want the bot's project and no cwd of the chat's folder", p)
	}
	// A project the bot names itself still wins over its own.
	d, err = decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Project: "/work/other"}))
	if err != nil || d.Delegations[0].HostProject != "/work/other" {
		t.Fatalf("a named project: %+v, %v", d.Delegations, err)
	}
}

// A worker a bot asked for starts from its project's default branch, which the launch marks; a launch of the owner's
// own keeps starting from the checkout they are in.
func TestAWorkerABotAskedForStartsFromTheProjectsDefaultBranch(t *testing.T) {
	d, err := decide(botState(0, "bot_pm"), NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x"}))
	if err != nil {
		t.Fatal(err)
	}
	if p := launchPayload(t, d.Effects[0]); !p.FromBot {
		t.Fatalf("launch = %+v, want fromBot so the worktree starts from the default branch", p)
	}
	own, err := decide(parentState("working", 0), NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "codex", Brief: "x"}))
	if err != nil {
		t.Fatal(err)
	}
	if p := launchPayload(t, own.Effects[0]); p.FromBot {
		t.Fatalf("a session of the owner's = %+v, want fromBot unset", p)
	}
}

// A bot's worker always gets a worktree of its own: it may not ask to run in the project's checkout, which is the
// owner's. A hand-off still runs in the receiving bot's Home chat.
func TestABotsWorkerIsRefusedTheProjectsOwnCheckout(t *testing.T) {
	st := botState(0, "bot_pm")
	_, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Isolation: "shared"}))
	if f := AsFailure(err); f == nil || f.Code != CodeInvalid || !strings.Contains(f.Message, "its own worktree") {
		t.Fatalf("a bot asking for a shared checkout: %v", err)
	}
	// The folder a Home chat runs in is no git repository, so that probe never downgrades a worker to a checkout.
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", OutsideGit: true}))
	if err != nil || d.Delegations[0].Isolation != "worktree" {
		t.Fatalf("a worker whose caller sits outside git = %+v, %v; want its own worktree", d.Delegations, err)
	}
	st.Hop.Target, st.Hop.From = "bot_qa", "PM"
	d, err = decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Bot: "QA", Isolation: "shared"}))
	if err != nil || d.Delegations[0].Isolation != IsolationHome {
		t.Fatalf("a hand-off = %+v, %v; want the receiving bot's Home chat", d.Delegations, err)
	}
}

func botEngine(t *testing.T) (*Engine, *Store) {
	t.Helper()
	s := openTest(t)
	putSession(t, s, Session{ID: "p", Agent: "claude", Access: "auto", Status: "working", Project: "/r", Cwd: "/r"})
	e := NewEngine(s, &fakeEffector{})
	e.Agent = agents
	t.Cleanup(e.Close)
	return e, s
}

// The engine asks the bot store about a delegate command only, with the session and the name the call gave, and
// stores the bot id the name resolved to.
func TestTheEngineLoadsTheHopForADelegateCommand(t *testing.T) {
	e, s := botEngine(t)
	var asked []string
	e.Bots = func(session, name string) Hop {
		asked = append(asked, session+"/"+name)
		return Hop{Caller: &botstore.Run{ID: "run_pm", BotID: "bot_pm", Kind: botstore.KindChat, Chain: []string{"bot_pm"}}, Target: "bot_qa", Group: "grp_1", Root: "p"}
	}
	if _, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Bot: "QA"})); err != nil {
		t.Fatal(err)
	}
	if ts, err := s.Delegations(`parent_id = ?`, "p"); err != nil || len(ts) != 1 || ts[0].BotID != "bot_qa" {
		t.Fatalf("stored %+v, %v", ts, err)
	}
	if _, err := e.Dispatch(NewCommand("m1", CmdMessageSend, "p", SendPayload{Text: "hello", Mode: "queue"})); err != nil {
		t.Fatal(err)
	}
	if len(asked) != 1 || asked[0] != "p/QA" {
		t.Fatalf("asked %v, want only p/QA", asked)
	}
}

// A hop the chain check refuses fails the command with its code and writes nothing; Refused hears the hop once,
// and does not hear a delegate command refused for another reason.
func TestARefusedHopIsHeardOnceAfterTheCommandFails(t *testing.T) {
	e, s := botEngine(t)
	refusal := &botstore.HopError{Code: botstore.CodeBotPaused, From: "QA", To: "PM"}
	e.Bots = func(string, string) Hop {
		return Hop{Caller: &botstore.Run{ID: "run_qa", BotID: "bot_qa", Kind: botstore.KindDelegated, Chain: []string{"bot_pm", "bot_qa"}, Depth: 1}, Err: refusal, Root: "root-agent"}
	}
	var heard []Hop
	e.Refused = func(h Hop) { heard = append(heard, h) }
	_, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Fix it", Bot: "PM"}))
	if f := AsFailure(err); err == nil || f.Code != botstore.CodeBotPaused {
		t.Fatalf("dispatch: %v, want bot_paused", err)
	}
	if len(heard) != 1 || heard[0].Root != "root-agent" || heard[0].Err != refusal {
		t.Fatalf("heard %+v", heard)
	}
	if ts, _ := s.Delegations(`parent_id = ?`, "p"); len(ts) != 0 {
		t.Fatalf("a refused hop stored %+v", ts)
	}
	_, err = e.Dispatch(NewCommand("d2", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: " ", Bot: "PM"}))
	if f := AsFailure(err); err == nil || f.Code != CodeInvalid || len(heard) != 1 {
		t.Fatalf("no brief: %v, heard %d", err, len(heard))
	}
}

// homeEngine is a PM bot's session p handing work to QA, whose Home chat home-qa the effector finds; a turn start
// says it started one.
func homeEngine(t *testing.T) (*Engine, *Store, *fakeEffector, *Sink) {
	t.Helper()
	s := openTest(t)
	putSession(t, s, Session{ID: "p", Agent: "claude", Access: "auto", Status: "working", Project: "/r", Cwd: "/r"})
	putSession(t, s, Session{ID: "home-qa", Agent: "claude", Access: "full", Status: "done", Project: "/r", Cwd: "/r"})
	f := &fakeEffector{result: func(e Effect) (map[string]any, error) {
		switch e.Kind {
		case EffHandoff:
			return map[string]any{"childId": "home-qa"}, nil
		case EffTurnStart:
			return started()
		}
		return nil, nil
	}}
	e := NewEngine(s, f)
	e.Agent = agents
	e.Bots = func(string, string) Hop {
		return Hop{Caller: &botstore.Run{ID: "run_pm", BotID: "bot_pm", Kind: botstore.KindChat, Chain: []string{"bot_pm"}}, Target: "bot_qa", From: "PM", Root: "p"}
	}
	k := NewSink(s)
	k.OnTurn = e.OnTurn
	t.Cleanup(func() { k.Close(); e.Close() })
	return e, s, f, k
}

func turnStarts(f *fakeEffector, lane string) []TurnPayload {
	f.mu.Lock()
	defer f.mu.Unlock()
	var out []TurnPayload
	for _, x := range f.ran {
		if x.Kind == EffTurnStart && x.Lane == lane {
			var p TurnPayload
			json.Unmarshal(x.Payload, &p)
			out = append(out, p)
		}
	}
	return out
}

// turn runs one turn of session whose reply is reply.
func turn(k *Sink, session string, n int64, reply string) {
	k.Summary(proto.AgentSummary{ID: session, Provider: "claude", Status: "working"})
	k.Item(session, 1, proto.Item{ID: fmt.Sprint(session, n, "a"), Seq: 2 * n, Kind: "assistant", Text: reply})
	k.Item(session, 1, proto.Item{ID: fmt.Sprint(session, n, "r"), Seq: 2*n + 1, Kind: "result", OK: true})
	k.Summary(proto.AgentSummary{ID: session, Provider: "claude", Status: "done"})
	k.Flush()
}

// handedTurn runs the turn of session that answers hand-off task with reply, as a chat does: it echoes the prompt, which
// names the task, from seq on.
func handedTurn(k *Sink, session string, seq int64, task, reply string) {
	k.Summary(proto.AgentSummary{ID: session, Provider: "claude", Status: "working"})
	k.Item(session, 1, proto.Item{ID: fmt.Sprint(session, seq, "u"), Seq: seq, Kind: "user", Text: "Hand-off from PM (task " + task + "): Test login"})
	k.Item(session, 1, proto.Item{ID: fmt.Sprint(session, seq, "a"), Seq: seq + 1, Kind: "assistant", Text: reply})
	k.Item(session, 1, proto.Item{ID: fmt.Sprint(session, seq, "r"), Seq: seq + 2, Kind: "result", OK: true})
	k.Summary(proto.AgentSummary{ID: session, Provider: "claude", Status: "done"})
	k.Flush()
}

// A hand-off to a Home chat in its owner's turn waits in its queue; the owner's turn ending settles nothing, the
// hand-off then goes as its own turn naming the sender, and that turn's reply settles the task.
func TestAHandOffToABusyHomeChatIsQueuedThenDeliveredAndSettledByItsTurn(t *testing.T) {
	e, s, f, k := homeEngine(t)
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
	k.Flush()
	r, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Title: "Test login", Bot: "QA"}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	json.Unmarshal(r.Result, &task)
	waitFor(t, func() bool {
		q, _ := s.Queue("home-qa", true)
		return len(q) == 1 && q[0].Origin == OriginHandoff && q[0].State == EntryPending
	})
	if got := turnStarts(f, "home-qa"); len(got) != 0 {
		t.Fatalf("a busy Home chat was sent %+v", got)
	}
	if home, _ := s.Session("home-qa"); home.ParentID != "" {
		t.Fatalf("the Home chat became a child of %s", home.ParentID)
	}
	k.Item("home-qa", 1, proto.Item{ID: "o1", Seq: 1, Kind: "assistant", Text: "Owner, here is your answer"})
	k.Item("home-qa", 1, proto.Item{ID: "o2", Seq: 2, Kind: "result", OK: true})
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "done"})
	k.Flush()
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa")) == 1 })
	p := turnStarts(f, "home-qa")[0]
	if p.Origin != OriginHandoff || !strings.Contains(p.Text, "Hand-off from PM") || len(p.Refs) != 1 || p.Refs[0] != task.TaskID {
		t.Fatalf("hand-off turn = %+v", p)
	}
	if ts, _ := s.Delegations(`task_id = ?`, task.TaskID); ts[0].Status != TaskWorking {
		t.Fatalf("the owner's turn settled the hand-off: %+v", ts[0])
	}
	handedTurn(k, "home-qa", 10, task.TaskID, "Login form passes")
	waitFor(t, func() bool {
		ts, _ := s.Delegations(`task_id = ?`, task.TaskID)
		return ts[0].Status == TaskCompleted
	})
	if ts, _ := s.Delegations(`task_id = ?`, task.TaskID); ts[0].Summary != "Login form passes" || ts[0].Depth != 1 {
		t.Fatalf("settled %+v", ts[0])
	}
}

// A hand-off is answered with its own turn's reply, though the owner's next turn began before that reply came through.
func TestAHandOffIsSettledWithItsOwnReplyWhenTheNextTurnIsAlreadyOn(t *testing.T) {
	e, s, f, k := homeEngine(t)
	r, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Bot: "QA"}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	json.Unmarshal(r.Result, &task)
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa")) == 1 })
	for _, status := range []string{"working", "done", "working"} {
		k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: status})
	}
	k.Item("home-qa", 1, proto.Item{ID: "u0", Seq: 1, Kind: "user", Text: "Hand-off from PM (task " + task.TaskID + "): Test login"})
	for i, text := range []string{"Login form passes", "Owner, here is your answer"} {
		n := int64(2*i + 1)
		k.Item("home-qa", 1, proto.Item{ID: fmt.Sprint("a", i), Seq: n + 1, Kind: "assistant", Text: text})
		k.Item("home-qa", 1, proto.Item{ID: fmt.Sprint("r", i), Seq: n + 2, Kind: "result", OK: true})
	}
	k.Flush()
	tasks := func() []Delegation {
		ts, _ := s.Delegations(`child_id = 'home-qa'`)
		return ts
	}
	waitFor(t, func() bool { ts := tasks(); return len(ts) == 1 && ts[0].Terminal() })
	if got := tasks()[0]; got.Status != TaskCompleted || got.Summary != "Login form passes" {
		t.Fatalf("settled %s with %q", got.Status, got.Summary)
	}
}

// A hand-off is answered with its own turn's reply, though the result of the turn before reached the timeline after
// this one began, which makes the turn read as ended before its own reply came through.
func TestAHandOffWaitsForItsOwnReplyWhenTheResultBeforeItCameLate(t *testing.T) {
	e, s, f, k := homeEngine(t)
	r, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Bot: "QA"}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	json.Unmarshal(r.Result, &task)
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa")) == 1 })
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
	k.Item("home-qa", 1, proto.Item{ID: "a0", Seq: 1, Kind: "assistant", Text: "Owner, here is your answer"})
	k.Item("home-qa", 1, proto.Item{ID: "r0", Seq: 2, Kind: "result", OK: true})
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "done"})
	k.Flush()
	time.Sleep(300 * time.Millisecond)
	k.Item("home-qa", 1, proto.Item{ID: "u1", Seq: 3, Kind: "user", Text: "Hand-off from PM (task " + task.TaskID + "): Test login"})
	k.Item("home-qa", 1, proto.Item{ID: "a1", Seq: 4, Kind: "assistant", Text: "Login form passes"})
	k.Item("home-qa", 1, proto.Item{ID: "r1", Seq: 5, Kind: "result", OK: true})
	k.Flush()
	waitFor(t, func() bool {
		ts, _ := s.Delegations(`task_id = ?`, task.TaskID)
		return ts[0].Terminal()
	})
	if ts, _ := s.Delegations(`task_id = ?`, task.TaskID); ts[0].Summary != "Login form passes" {
		t.Fatalf("settled with %q", ts[0].Summary)
	}
}

// A Home chat on a linked host takes a hand-off as a prompt that says no more than that it arrived: the task settles by
// the turn there whose message it is, with that turn's reply, and not by its owner's turns around it.
func TestAHandOffToAHomeOnALinkedHostIsSettledByItsTurnThere(t *testing.T) {
	const home = "devbox/home-qa"
	e, s, f, k := homeEngine(t)
	putSession(t, s, Session{ID: home, Agent: "claude", Access: "full", Status: "done", Project: "/r", Cwd: "/r"})
	f.result = func(e Effect) (map[string]any, error) {
		if e.Kind == EffHandoff {
			return map[string]any{"childId": home}, nil
		}
		return nil, nil
	}
	if _, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Bot: "QA"})); err != nil {
		t.Fatal(err)
	}
	waitFor(t, func() bool { return len(turnStarts(f, home)) == 1 })
	var seq int64
	runs := func(prompt, reply string) {
		k.Summary(proto.AgentSummary{ID: home, Provider: "claude", Status: "working"})
		for _, it := range []proto.Item{{Kind: "user", Text: prompt}, {Kind: "assistant", Text: reply}, {Kind: "result", OK: true}} {
			seq++
			it.ID, it.Seq = fmt.Sprint("i", seq), seq
			k.Item(home, 1, it)
		}
		k.Summary(proto.AgentSummary{ID: home, Provider: "claude", Status: "done"})
		k.Flush()
	}
	task := func() Delegation {
		ts, _ := s.Delegations(`child_id = ?`, home)
		return ts[0]
	}
	runs("What's next?", "Owner, here is your answer")
	time.Sleep(150 * time.Millisecond)
	if got := task(); got.Status != TaskWorking {
		t.Fatalf("the owner's turn settled the hand-off: %+v", got)
	}
	runs(turnStarts(f, home)[0].Text, "Login form passes")
	runs("Thanks", "You're welcome")
	waitFor(t, func() bool { return task().Terminal() })
	if got := task(); got.Status != TaskCompleted || got.Summary != "Login form passes" {
		t.Fatalf("settled %s with %q", got.Status, got.Summary)
	}
}

// A hand-off the Home chat hands on records one more hand-off of depth; the engine finds the depth from the turn.
func TestAHandOffFromAHandOffsTurnRecordsTheNextDepth(t *testing.T) {
	e, s, f, k := homeEngine(t)
	if _, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test it", Bot: "QA"})); err != nil {
		t.Fatal(err)
	}
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa")) == 1 })
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
	k.Flush()
	r, err := e.Dispatch(NewCommand("d2", CmdDelegate, "home-qa", DelegatePayload{Agent: "claude", Brief: "Check the copy", Bot: "Writer"}))
	if err != nil {
		t.Fatal(err)
	}
	var next Delegation
	json.Unmarshal(r.Result, &next)
	if ts, _ := s.Delegations(`task_id = ?`, next.TaskID); len(ts) != 1 || ts[0].Depth != 2 {
		t.Fatalf("depth = %+v, want 2", ts)
	}
}

// A Home chat ended after its turn hands what it still has queued to the Home that follows it: the hand-off is sent
// there, its task answers from there, and the old chat's close fails nothing.
func TestAnEndedHomeChatMovesItsQueuedHandOffsToTheNextHome(t *testing.T) {
	e, s, f, k := homeEngine(t)
	putSession(t, s, Session{ID: "home-qa2", Agent: "claude", Access: "full", Status: "done", Project: "/r", Cwd: "/r"})
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
	k.Flush()
	r, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Title: "Test login", Bot: "QA"}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	json.Unmarshal(r.Result, &task)
	waitFor(t, func() bool {
		q, _ := s.Queue("home-qa", true)
		return len(q) == 1 && q[0].State == EntryPending
	})
	if _, err := e.Dispatch(NewCommand("", CmdHomeMove, "home-qa", TaskPayload{ChildID: "home-qa2"})); err != nil {
		t.Fatal(err)
	}
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa2")) == 1 })
	if p := turnStarts(f, "home-qa2")[0]; p.Origin != OriginHandoff || len(p.Refs) != 1 || p.Refs[0] != task.TaskID {
		t.Fatalf("moved turn = %+v", p)
	}
	turn(k, "home-qa", 1, "Owner, here is your answer")
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "closed"})
	k.Flush()
	if got := turnStarts(f, "home-qa"); len(got) != 0 {
		t.Fatalf("the ended Home chat was sent %+v", got)
	}
	if ts, _ := s.Delegations(`task_id = ?`, task.TaskID); ts[0].Status != TaskWorking || ts[0].ChildID != "home-qa2" {
		t.Fatalf("after the old Home closed: %+v", ts[0])
	}
	handedTurn(k, "home-qa2", 10, task.TaskID, "Login form passes")
	waitFor(t, func() bool {
		ts, _ := s.Delegations(`task_id = ?`, task.TaskID)
		return ts[0].Status == TaskCompleted && ts[0].Summary == "Login form passes"
	})
}

// A Home chat that can't hand on what it has queued, as the one that follows it closed already, keeps it all.
func TestAHomeChatKeepsItsQueueWhenTheNextHomeHasClosed(t *testing.T) {
	e, s, f, k := homeEngine(t)
	putSession(t, s, Session{ID: "home-qa2", Agent: "claude", Access: "full", Status: "closed", Project: "/r", Cwd: "/r"})
	k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
	k.Flush()
	r, err := e.Dispatch(NewCommand("d1", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test the login form", Bot: "QA"}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	json.Unmarshal(r.Result, &task)
	waitFor(t, func() bool {
		q, _ := s.Queue("home-qa", true)
		return len(q) == 1
	})
	for _, to := range []string{"home-qa2", "home-unheard-of"} {
		if _, err := e.Dispatch(NewCommand("", CmdHomeMove, "home-qa", TaskPayload{ChildID: to})); err == nil {
			t.Fatalf("the queue moved to %s", to)
		}
	}
	if q, _ := s.Queue("home-qa", true); len(q) != 1 || q[0].State != EntryPending {
		t.Fatalf("queue = %+v, want the hand-off still pending", q)
	}
	turn(k, "home-qa", 1, "Owner, here is your answer")
	waitFor(t, func() bool { return len(turnStarts(f, "home-qa")) == 1 })
	handedTurn(k, "home-qa", 10, task.TaskID, "Login form passes")
	waitFor(t, func() bool {
		ts, _ := s.Delegations(`child_id = 'home-qa'`)
		return len(ts) == 1 && ts[0].Status == TaskCompleted
	})
}

// What a Home chat hands on lands behind what the next one has queued already, in its own order; one whose bot is
// paused holds it.
func TestAMovedQueueLandsBehindWhatTheNextHomeHasQueued(t *testing.T) {
	for _, asleep := range []bool{false, true} {
		e, s, _, k := homeEngine(t)
		putSession(t, s, Session{ID: "home-qa2", Agent: "claude", Access: "full", Status: "working", Project: "/r", Cwd: "/r"})
		k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
		k.Flush()
		for _, m := range [][2]string{{"home-qa2", "first"}, {"home-qa", "second"}, {"home-qa", "third"}} {
			if _, err := e.Dispatch(NewCommand("", CmdMessageSend, m[0], SendPayload{Text: m[1], Mode: "queue"})); err != nil {
				t.Fatal(err)
			}
		}
		e.Asleep = func(string) bool { return asleep }
		if _, err := e.Dispatch(NewCommand("", CmdHomeMove, "home-qa", TaskPayload{ChildID: "home-qa2"})); err != nil {
			t.Fatal(err)
		}
		// Nothing is left to wait for: the move and the landing are one write.
		q, _ := s.Queue("home-qa2", true)
		var got []string
		for _, x := range q {
			got = append(got, x.Text)
		}
		if !slices.Equal(got, []string{"first", "second", "third"}) || pausedEntry(q[1]) != asleep || pausedEntry(q[2]) != asleep {
			t.Errorf("asleep %v: the next Home's queue = %+v", asleep, q)
		}
	}
}

// A queued message that a Home chat's end moved to the next Home is found again there, as an entry of the next Home,
// whether that chat was busy or idle.
func TestAMovedQueueEntryIsFoundAgainWhereItWent(t *testing.T) {
	for _, status := range []string{"working", "done"} {
		t.Run(status, func(t *testing.T) {
			e, s, f, k := homeEngine(t)
			putSession(t, s, Session{ID: "home-qa2", Agent: "claude", Access: "full", Status: status, Project: "/r", Cwd: "/r"})
			k.Summary(proto.AgentSummary{ID: "home-qa", Provider: "claude", Status: "working"})
			k.Flush()
			r, err := e.Dispatch(NewCommand("w1", CmdMessageSend, "home-qa", SendPayload{Text: "Ticket #42 was merged.", Mode: "queue", Origin: OriginTicket}))
			if err != nil {
				t.Fatal(err)
			}
			var sent struct{ EntryID string }
			json.Unmarshal(r.Result, &sent)
			if _, _, ok := s.Moved(sent.EntryID); ok {
				t.Fatal("an entry still in its chat counts as moved")
			}
			if _, err := e.Dispatch(NewCommand("", CmdHomeMove, "home-qa", TaskPayload{ChildID: "home-qa2"})); err != nil {
				t.Fatal(err)
			}
			waitFor(t, func() bool { _, _, ok := s.Moved(sent.EntryID); return ok })
			session, entry, _ := s.Moved(sent.EntryID)
			if session != "home-qa2" || entry != sent.EntryID+"@home-qa2" {
				t.Fatalf("moved to %q as entry %q, want home-qa2 as %s@home-qa2", session, entry, sent.EntryID)
			}
			if q, _ := s.Queue("home-qa", false); len(q) != 1 || q[0].State != EntryCancelled {
				t.Fatalf("queue of the old Home = %+v, want its entry cancelled", q)
			}
			if status == "done" {
				waitFor(t, func() bool { return len(turnStarts(f, "home-qa2")) == 1 })
			}
		})
	}
}

// A bot's worker runs on any harness its owner allows it, and on no other; the refusal names the allowed ones.
func TestABotsWorkerRunsOnlyOnAHarnessItsOwnerAllows(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Target = agents("codex")
	st.Hop.Workers = []string{"claude", "codex"}
	if _, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "codex", Brief: "x"})); err != nil {
		t.Fatalf("an allowed harness: %v", err)
	}
	st.Target = agents("pi")
	_, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "pi", Brief: "x"}))
	if f := AsFailure(err); f == nil || f.Code != CodeInvalid || !strings.Contains(f.Message, "claude or codex") {
		t.Fatalf("a harness not allowed: %v", err)
	}
}

func TestOnlyAnOwnerThreadMayDelegateFromAnIdleHome(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Session.Status = "idle"
	p := DelegatePayload{Agent: "claude", Brief: "Review"}
	if _, err := decide(st, NewCommand("a", CmdDelegate, "p", p)); err == nil {
		t.Fatal("agent delegated between turns")
	}
	p.OwnerThread = true
	if _, err := decide(parentState("idle", 0), NewCommand("b", CmdDelegate, "p", p)); err == nil {
		t.Fatal("a plain session created a bot thread")
	}
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", p))
	if err != nil || len(d.Delegations) != 1 || d.Delegations[0].Status != TaskStarting {
		t.Fatalf("immediate start: %+v %v", d, err)
	}
	st.Hop.AskStart = true
	d, err = decide(st, NewCommand("d", CmdDelegate, "p", p))
	if err != nil || len(d.Delegations) != 1 || !d.Delegations[0].AwaitsStart || len(d.Effects) != 0 {
		t.Fatalf("ask first: %+v %v", d, err)
	}
}
