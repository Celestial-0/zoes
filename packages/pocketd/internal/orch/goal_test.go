package orch

import (
	"encoding/json"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

func openGoal(retries int, criteria ...CriterionSpec) Goal {
	d, err := decide(botState(0, "bot_pm"), NewCommand("g", CmdGoalOpen, "p", GoalPayload{Text: "Fix the sign-in bug and prove it stays fixed", Criteria: criteria, Retries: retries}))
	if err != nil {
		panic(err)
	}
	return d.Goals[0]
}

func goalState(g Goal, tasks ...Delegation) State {
	st := botState(0, "bot_pm")
	st.Goal, st.GoalTasks, st.Worker = &g, tasks, &Session{ID: "w1", Status: "idle"}
	return st
}

func onGoal(t *testing.T, st State, kind string, p GoalPayload) (Goal, error) {
	t.Helper()
	p.GoalID = st.Goal.ID
	d, err := decide(st, NewCommand("x", kind, "p", p))
	if err != nil {
		return Goal{}, err
	}
	return d.Goals[0], nil
}

func refusedWith(t *testing.T, err error, code string) {
	t.Helper()
	if err == nil || AsFailure(err).Code != code {
		t.Fatalf("err = %v, want %s", err, code)
	}
}

func worker(id, child, status string, created int64) Delegation {
	return Delegation{TaskID: id, ChildID: child, ParentID: "p", Status: status, Isolation: "worktree", Goal: "goal_g_1", CreatedAt: created}
}

func TestTwoWorkersOfOneGoalBothNameItAndItsOwnerIsTheBot(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Sign-in works"})
	if g.Owner != "bot_pm" || g.State != GoalOpen || g.Criteria[0].ID != "c1" {
		t.Fatalf("goal = %+v", g)
	}
	for _, title := range []string{"Fix", "Test"} {
		d, err := decide(goalState(g), NewCommand("d"+title, CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: title, Goal: g.ID}))
		if err != nil {
			t.Fatal(err)
		}
		if d.Delegations[0].Goal != g.ID || d.Goals[0].Owner != "bot_pm" {
			t.Fatalf("%s: task %+v goal %+v", title, d.Delegations[0], d.Goals[0])
		}
	}
}

func TestAGoalStaysOpenWhileOneOfItsWorkersStillRuns(t *testing.T) {
	g := openGoal(0)
	_, err := onGoal(t, goalState(g, worker("t1", "w1", TaskCompleted, 1), worker("t2", "w2", TaskWorking, 2)), CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
	waiting := "QA's run of the login suite"
	got, err := onGoal(t, goalState(g, worker("t2", "w2", TaskWorking, 2)), CmdGoalUpdate, GoalPayload{Blocker: &waiting})
	if err != nil || got.Blocker != waiting || got.State != GoalOpen {
		t.Fatalf("goal = %+v, %v", got, err)
	}
}

func TestAWorkersClaimMeetsACriterionOnlyWhenItNeedsNoVerifying(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "A draft PR is open"}, CriterionSpec{Text: "A second click submits once", Verify: true})
	claim := Check{Status: CheckPassed, Claim: true}
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: claim})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c2", Check: claim})
	_, err := onGoal(t, goalState(g), CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
	if !strings.Contains(err.Error(), "A second click submits once") || strings.Contains(err.Error(), "draft PR") {
		t.Fatalf("refusal names %q", err)
	}
	g, err = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c2", Check: Check{Status: CheckPassed, How: "go test -run TestDoubleSubmit", Evidence: "ok 1 passed", Revision: "abc123"}})
	if err != nil {
		t.Fatal(err)
	}
	if done, err := onGoal(t, goalState(g), CmdGoalUpdate, GoalPayload{State: GoalDone}); err != nil || done.State != GoalDone {
		t.Fatalf("done = %+v, %v", done, err)
	}
}

func TestACheckNeedsItsEvidenceAndAnUnverifiedOneItsReasonAndNextStep(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Focus reaches the last row", Verify: true})
	for _, k := range []Check{{Status: CheckPassed}, {Status: CheckFailed, How: "ran it"}, {Status: CheckPassed, How: "ran it", Evidence: "ok"}, {Status: CheckUnverified, Reason: "no browser"}, {Status: "maybe"}} {
		_, err := onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: k})
		refusedWith(t, err, CodeInvalid)
	}
	got, err := onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckUnverified, Reason: "no browser here", Next: "run the e2e suite on a Mac"}})
	if err != nil || len(got.Criteria[0].Checks) != 1 || got.Met(got.Criteria[0]) {
		t.Fatalf("goal = %+v, %v", got, err)
	}
}

func TestAnEditAfterACheckMakesItStaleUntilRechecked(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "A second click submits once", Verify: true})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckPassed, How: "test", Evidence: "ok", Revision: "abc123"}})
	st := goalState(g)
	st.Now = 5
	task := worker("t1", "w1", TaskWorking, 1)
	st.Task = &task
	d, err := decide(st, NewCommand("s", CmdDelegateSettle, "p", TaskPayload{TaskID: "t1", Status: TaskCompleted, Diff: proto.WorkDiff{Files: 2}}))
	if err != nil || len(d.Goals) != 1 {
		t.Fatalf("settle = %+v, %v", d.Goals, err)
	}
	if after := d.Goals[0]; after.Met(after.Criteria[0]) || !strings.Contains(GoalText(after), "stale") {
		t.Fatalf("still met after an edit: %+v", after)
	}
	d, _ = decide(st, NewCommand("s2", CmdDelegateSettle, "p", TaskPayload{TaskID: "t1", Status: TaskCompleted}))
	if len(d.Goals) != 0 {
		t.Fatalf("a run that changed nothing staled the goal: %+v", d.Goals)
	}
}

func TestAHandOffWithAGoalMakesTheOtherBotAnswerForItAndARefusedOneChangesNothing(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Sign-in works"})
	st := goalState(g)
	st.Hop.Target, st.Hop.From = "bot_qa", "PM"
	d, err := decide(st, NewCommand("h", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Take this over", Bot: "QA", Goal: g.ID}))
	if err != nil {
		t.Fatal(err)
	}
	moved := d.Goals[0]
	if moved.Owner != "bot_qa" || moved.Text != g.Text || len(moved.History) != 1 || !strings.Contains(d.Delegations[0].Brief, "Sign-in works") {
		t.Fatalf("goal %+v brief %q", moved, d.Delegations[0].Brief)
	}
	if _, err := onGoal(t, goalState(moved), CmdGoalUpdate, GoalPayload{Next: new("x")}); AsFailure(err).Code != CodeForbidden {
		t.Fatalf("the old owner still changes it: %v", err)
	}
	st.Hop.Err = &botstore.HopError{Code: botstore.CodeBotPaused, From: "PM", To: "QA"}
	d, err = decide(st, NewCommand("h2", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Take this over", Bot: "QA", Goal: g.ID}))
	if err == nil || len(d.Goals) != 0 {
		t.Fatalf("refused hand-off wrote %+v, %v", d.Goals, err)
	}
}

func TestAFailureGoesBackToItsWorkerOnlyWithinTheRetriesTheOwnerAllows(t *testing.T) {
	failed := Check{Status: CheckFailed, How: "pressed Tab through the table", Evidence: "focus skipped the last row", Revision: "abc123"}
	retry := func(g Goal, task Delegation, tasks ...Delegation) (Decision, error) {
		st := goalState(g, append([]Delegation{task}, tasks...)...)
		st.Task = &task
		return decide(st, NewCommand("r", CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: task.TaskID, Criterion: "c1", Expected: "focus reaches every row"}))
	}
	off := openGoal(0, CriterionSpec{Text: "Keyboard reaches every row", Verify: true})
	off, _ = onGoal(t, goalState(off), CmdGoalCheck, GoalPayload{Criterion: "c1", TaskID: "t1", Check: failed})
	_, err := retry(off, worker("t1", "w1", TaskCompleted, 1))
	refusedWith(t, err, CodeForbidden)

	g := openGoal(1, CriterionSpec{Text: "Keyboard reaches every row", Verify: true})
	_, err = retry(g, worker("t1", "w1", TaskCompleted, 1))
	refusedWith(t, err, CodeConflict) // nothing failed yet
	unverified, _ := onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckUnverified, Reason: "no access", Next: "grant it"}})
	_, err = retry(unverified, worker("t1", "w1", TaskCompleted, 1))
	refusedWith(t, err, CodeConflict)

	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", TaskID: "t1", Check: failed})
	_, err = retry(g, worker("t1", "w1", TaskCancelled, 1))
	refusedWith(t, err, CodeConflict)
	paused := goalState(g)
	paused.Asleep = true
	task := worker("t1", "w1", TaskCompleted, 1)
	paused.Task = &task
	_, err = decide(paused, NewCommand("r", CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: "t1", Criterion: "c1"}))
	refusedWith(t, err, CodeConflict)

	d, err := retry(g, worker("t1", "w1", TaskCompleted, 1))
	if err != nil {
		t.Fatal(err)
	}
	if len(d.Follow) != 1 || d.Follow[0].Session != "w1" || len(d.Goals[0].Attempts) != 1 {
		t.Fatalf("retry = %+v", d)
	}
	var sent SendPayload
	decode(d.Follow[0], &sent)
	for _, want := range []string{g.Text, "Keyboard reaches every row", "focus skipped the last row", "abc123", "weakening a test"} {
		if !strings.Contains(sent.Text, want) {
			t.Errorf("brief lacks %q:\n%s", want, sent.Text)
		}
	}
	used := d.Goals[0]
	if again, err := retry(used, worker("t1", "w1", TaskCompleted, 1)); err != nil || len(again.Follow) != 0 || len(again.Goals[0].Attempts) != 1 {
		t.Fatalf("the same result twice: %+v, %v", again, err)
	}
	_, err = retry(used, worker("t2", "w1", TaskCompleted, 2))
	refusedWith(t, err, CodeConflict)
	if !strings.Contains(err.Error(), "used its 1 retries") {
		t.Fatalf("refusal %q", err)
	}
}

func TestOnlyTheOwnerClosesAGoalThatFallsShort(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Sign-in works", Verify: true})
	_, err := onGoal(t, goalState(g), CmdGoalUpdate, GoalPayload{State: GoalClosed})
	refusedWith(t, err, CodeForbidden)
	closed, err := onGoal(t, goalState(g), CmdGoalUpdate, GoalPayload{State: GoalClosed, Owner: true})
	if err != nil || closed.State != GoalClosed {
		t.Fatalf("closed = %+v, %v", closed, err)
	}
	_, err = onGoal(t, goalState(closed), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckPassed, Claim: true}})
	refusedWith(t, err, CodeConflict)
}

// A restart keeps the goal, its owner and the attempts it used, so the same failed result read again starts nothing.
func TestAGoalAndItsRetriesOutliveARestart(t *testing.T) {
	dir := t.TempDir()
	s, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	putSession(t, s, Session{ID: "p", Agent: "claude", Access: "auto", Status: "working", Project: "/r", Cwd: "/r"})
	putSession(t, s, Session{ID: "w1", Agent: "claude", Status: "idle"})
	hop := func(string, string) Hop {
		return Hop{Caller: &botstore.Run{ID: "run_pm", BotID: "bot_pm", Kind: botstore.KindChat, Chain: []string{"bot_pm"}}, Project: "/r"}
	}
	e := NewEngine(s, nil)
	e.Agent, e.Bots = agents, hop
	r, err := e.Dispatch(NewCommand("open", CmdGoalOpen, "p", GoalPayload{Text: "Fix keyboard focus", Retries: 1, Criteria: []CriterionSpec{{Text: "Focus reaches the last row", Verify: true}}}))
	if err != nil {
		t.Fatal(err)
	}
	var goal Goal
	decodeJSON(t, r.Result, &goal)
	r, err = e.Dispatch(NewCommand("work", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Fix focus", Goal: goal.ID}))
	if err != nil {
		t.Fatal(err)
	}
	var task Delegation
	decodeJSON(t, r.Result, &task)
	for _, c := range []Command{
		NewCommand("started", CmdDelegateStarted, "p", TaskPayload{TaskID: task.TaskID, ChildID: "w1"}),
		NewCommand("settled", CmdDelegateSettle, "p", TaskPayload{TaskID: task.TaskID, Status: TaskCompleted, Summary: "done"}),
		NewCommand("check", CmdGoalCheck, "p", GoalPayload{GoalID: goal.ID, Criterion: "c1", TaskID: task.TaskID, Check: Check{Status: CheckFailed, How: "Tab", Evidence: "skips the last row", Revision: "abc123"}}),
		NewCommand("retry", CmdGoalRetry, "p", GoalPayload{GoalID: goal.ID, TaskID: task.TaskID, Criterion: "c1"}),
	} {
		if _, err := e.Dispatch(c); err != nil {
			t.Fatalf("%s: %v", c.ID, err)
		}
	}
	e.Close()
	s.Close()

	s, _ = Open(dir)
	defer s.Close()
	e = NewEngine(s, nil)
	e.Agent, e.Bots = agents, hop
	defer e.Close()
	if _, err := e.Dispatch(NewCommand("retry-again", CmdGoalRetry, "p", GoalPayload{GoalID: goal.ID, TaskID: task.TaskID, Criterion: "c1"})); err != nil {
		t.Fatal(err)
	}
	after, err := s.Goal(goal.ID)
	if err != nil || after == nil || after.Owner != "bot_pm" || len(after.Attempts) != 1 || len(after.Criteria[0].Checks) != 1 {
		t.Fatalf("after restart = %+v, %v", after, err)
	}
	if ts, _ := s.Delegations(`goal_id = ?`, goal.ID); len(ts) != 1 {
		t.Fatalf("goal tasks = %+v", ts)
	}
	var sent []string
	rows, _ := s.db.Query(`SELECT json_extract(payload, '$.text') FROM outbox WHERE session_id = 'w1' AND kind = ?`, EffTurnStart)
	for rows.Next() {
		var text string
		rows.Scan(&text)
		sent = append(sent, text)
	}
	rows.Close()
	if len(sent) != 1 || !strings.Contains(sent[0], "skips the last row") {
		t.Fatalf("sent to w1 = %q, want the one corrective brief", sent)
	}
}

func decodeJSON(t *testing.T, raw json.RawMessage, v any) {
	t.Helper()
	if err := json.Unmarshal(raw, v); err != nil {
		t.Fatal(err)
	}
}

func TestAWorkerOfTheBotCannotCheckOrCloseItsGoal(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Sign-in works", Verify: true})
	st := goalState(g)
	st.Hop.Caller.Kind = botstore.KindWorker
	_, err := onGoal(t, st, CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckPassed, How: "t", Evidence: "ok", Revision: "a"}})
	refusedWith(t, err, CodeForbidden)
}

func TestAQueuedWorkerKeepsItsGoalOpen(t *testing.T) {
	_, err := onGoal(t, goalState(openGoal(0), worker("t1", "", TaskQueued, 1)), CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
}

func TestEachFailedCriterionOfOneResultGoesBackOnItsOwn(t *testing.T) {
	failed := Check{Status: CheckFailed, How: "ran it", Evidence: "broke", Revision: "abc"}
	g := openGoal(2, CriterionSpec{Text: "One"}, CriterionSpec{Text: "Two"})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", TaskID: "t1", Check: failed})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c2", TaskID: "t1", Check: failed})
	var ids []string
	for _, c := range []string{"c1", "c2"} {
		task := worker("t1", "w1", TaskCompleted, 1)
		st := goalState(g, task)
		st.Task = &task
		d, err := decide(st, NewCommand("r"+c, CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: "t1", Criterion: c}))
		if err != nil || len(d.Follow) != 1 {
			t.Fatalf("%s: %+v, %v", c, d, err)
		}
		var sent SendPayload
		decode(d.Follow[0], &sent)
		if sent.Origin != OriginContext {
			t.Fatalf("%s: origin %q", c, sent.Origin)
		}
		ids = append(ids, d.Follow[0].ID)
		g = d.Goals[0]
	}
	if ids[0] == ids[1] || len(g.Attempts) != 2 {
		t.Fatalf("ids %v attempts %+v", ids, g.Attempts)
	}
}

func TestTheBotAGoalWasHandedToCanCallItDoneInsideTheHandOff(t *testing.T) {
	g := openGoal(0)
	g.Owner = "bot_pm"
	handoff := Delegation{TaskID: "h1", ChildID: "p", Isolation: IsolationHome, Status: TaskWorking, Goal: g.ID}
	if done, err := onGoal(t, goalState(g, handoff), CmdGoalUpdate, GoalPayload{State: GoalDone}); err != nil || done.State != GoalDone {
		t.Fatalf("done = %+v, %v", done, err)
	}
}

func TestAFailedHandOffGivesTheGoalBack(t *testing.T) {
	g := openGoal(0)
	st := goalState(g)
	st.Hop.Target = "bot_qa"
	d, err := decide(st, NewCommand("h", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Take it", Bot: "QA", Goal: g.ID}))
	if err != nil {
		t.Fatal(err)
	}
	moved, task := d.Goals[0], d.Delegations[0]
	back := goalState(moved)
	back.Task = &task
	d, err = decide(back, NewCommand("f", CmdDelegateFailed, "p", TaskPayload{TaskID: task.TaskID}))
	if err != nil || len(d.Goals) != 1 || d.Goals[0].Owner != "bot_pm" {
		t.Fatalf("after the failed hand-off: %+v, %v", d.Goals, err)
	}
}

func TestARunWithTheSameLineCountsStillStalesChecks(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Works", Verify: true})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckPassed, How: "t", Evidence: "ok", Revision: "a"}})
	first := worker("t1", "w1", TaskCompleted, 1)
	first.Diff = proto.WorkDiff{Files: 2}
	again := worker("t2", "w1", TaskWorking, 2)
	st := goalState(g, first, again)
	st.Now, st.Task = 9, &again
	d, _ := decide(st, NewCommand("s", CmdDelegateSettle, "p", TaskPayload{TaskID: "t2", Status: TaskCompleted, Diff: proto.WorkDiff{Files: 2}}))
	if len(d.Goals) != 1 || d.Goals[0].Edits != 1 {
		t.Fatalf("a run that may have rewritten lines left checks fresh: %+v", d.Goals)
	}
}

func TestOnlyTheSessionThatStartedAWorkerSendsItBack(t *testing.T) {
	g := openGoal(1, CriterionSpec{Text: "Works", Verify: true})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", TaskID: "t1", Check: Check{Status: CheckFailed, How: "t", Evidence: "no", Revision: "a"}})
	other := worker("t1", "w1", TaskCompleted, 1)
	other.ParentID = "someone_else"
	st := goalState(g, other)
	st.Task = &other
	_, err := decide(st, NewCommand("r", CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: "t1", Criterion: "c1"}))
	refusedWith(t, err, CodeForbidden)
}

func TestFailedHandOffsGiveTheGoalBackOneBotAtATime(t *testing.T) {
	g := openGoal(0)
	g.Owner = "bot_c"
	g.History = []GoalEvent{{Text: "a→b", From: "bot_pm", To: "bot_b", Task: "h_bot_b"}, {Text: "b→c", From: "bot_b", To: "bot_c", Task: "h_bot_c"}}
	settle := func(g Goal, bot string) Goal {
		h := Delegation{TaskID: "h_" + bot, ChildID: "s_" + bot, ParentID: "p", BotID: bot, Status: TaskWorking, Isolation: IsolationHome, Goal: g.ID}
		st := goalState(g, h)
		st.Task = &h
		d, err := decide(st, NewCommand("f"+bot, CmdDelegateFailed, "p", TaskPayload{TaskID: h.TaskID}))
		if err != nil || len(d.Goals) != 1 {
			t.Fatalf("failing %s: %+v, %v", bot, d.Goals, err)
		}
		return d.Goals[0]
	}
	if g = settle(g, "bot_c"); g.Owner != "bot_b" {
		t.Fatalf("after c: owner %s", g.Owner)
	}
	if g = settle(g, "bot_b"); g.Owner != "bot_pm" {
		t.Fatalf("after b: owner %s", g.Owner)
	}
}

func failedOn(t *testing.T, g Goal, task string) Goal {
	t.Helper()
	g, err := onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", TaskID: task, Check: Check{Status: CheckFailed, How: "t", Evidence: "no", Revision: "a"}})
	if err != nil {
		t.Fatal(err)
	}
	return g
}

func retryOn(g Goal, task Delegation, tasks ...Delegation) (Decision, error) {
	st := goalState(g, append([]Delegation{task}, tasks...)...)
	st.Task = &task
	return decide(st, NewCommand("r", CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: task.TaskID, Criterion: "c1"}))
}

func TestAFailureOfOneWorkersResultDoesNotSendAnotherWorkerBack(t *testing.T) {
	g := failedOn(t, openGoal(1, CriterionSpec{Text: "Works", Verify: true}), "t1")
	_, err := retryOn(g, worker("t2", "w2", TaskCompleted, 2), worker("t1", "w1", TaskCompleted, 1))
	refusedWith(t, err, CodeConflict)
}

func TestARetryToAClosedWorkerIsRefusedAndSpendsNothing(t *testing.T) {
	g := failedOn(t, openGoal(1, CriterionSpec{Text: "Works", Verify: true}), "t1")
	task := worker("t1", "w1", TaskCompleted, 1)
	st := goalState(g, task)
	st.Task, st.Worker = &task, &Session{ID: "w1", Status: "closed", ClosedAt: 5}
	d, err := decide(st, NewCommand("r", CmdGoalRetry, "p", GoalPayload{GoalID: g.ID, TaskID: "t1", Criterion: "c1"}))
	refusedWith(t, err, CodeConflict)
	if len(d.Goals) != 0 {
		t.Fatalf("a refused retry wrote %+v", d.Goals)
	}
}

func TestACorrectionStillRunningIsNoNewerResult(t *testing.T) {
	g := failedOn(t, openGoal(2, CriterionSpec{Text: "Works", Verify: true}), "t1")
	if _, err := retryOn(g, worker("t1", "w1", TaskCompleted, 1), worker("t2", "w1", TaskWorking, 2)); err != nil {
		t.Fatalf("refused behind a running correction: %v", err)
	}
	_, err := retryOn(g, worker("t1", "w1", TaskCompleted, 1), worker("t2", "w1", TaskCompleted, 2))
	refusedWith(t, err, CodeConflict)
}

func TestAGoalIsNotDoneWhileACorrectionWaitsToStart(t *testing.T) {
	g := openGoal(1, CriterionSpec{Text: "Works"})
	g.Attempts = []Attempt{{Task: "t1", Criterion: "c1", At: 3}}
	g.Criteria[0].Checks = []Check{{Status: CheckPassed, How: "t", Evidence: "ok", Revision: "a"}}
	_, err := onGoal(t, goalState(g, worker("t1", "w1", TaskCompleted, 1)), CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
	if _, err := onGoal(t, goalState(g, worker("t1", "w1", TaskCompleted, 1), worker("t2", "w1", TaskCompleted, 4)), CmdGoalUpdate, GoalPayload{State: GoalDone}); err != nil {
		t.Fatalf("done after the correction reported: %v", err)
	}
}

func TestAHandOffQueuedBehindTheCallersTurnKeepsTheGoalOpen(t *testing.T) {
	g := openGoal(0)
	h := Delegation{TaskID: "h1", ChildID: "p", BotID: "bot_pm", Status: TaskWorking, Isolation: IsolationHome, Goal: g.ID}
	st := goalState(g, h)
	st.Queue = []QueueEntry{{ID: "q", State: EntryPending, Origin: OriginHandoff, Refs: []string{"h1"}}}
	_, err := onGoal(t, st, CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
}

func TestOnlyTheHandOffThatGaveTheGoalGivesItBack(t *testing.T) {
	g := openGoal(0)
	g.Owner = "bot_b"
	g.History = []GoalEvent{{From: "bot_pm", To: "bot_b", Task: "h1"}, {From: "bot_b", To: "bot_c", Task: "h2"}, {From: "bot_c", To: "bot_b", Task: "h3"}}
	cancel := func(id string) []Goal {
		h := Delegation{TaskID: id, ChildID: "s_b", ParentID: "p", BotID: "bot_b", Status: TaskWorking, Isolation: IsolationHome, Goal: g.ID}
		st := goalState(g, h)
		st.Task, st.Subtree = &h, []Delegation{h}
		d, err := decide(st, NewCommand("c"+id, CmdDelegateCancel, "p", TaskPayload{TaskID: id}))
		if err != nil {
			t.Fatal(err)
		}
		return d.Goals
	}
	if got := cancel("h1"); len(got) != 0 {
		t.Fatalf("cancelling an earlier hand-off moved the goal: %+v", got)
	}
	if got := cancel("h3"); len(got) != 1 || got[0].Owner != "bot_c" {
		t.Fatalf("cancelling the hand-off that gave it: %+v", got)
	}
}

func TestARunThatRevertsTheBranchStalesChecks(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Works", Verify: true})
	first := worker("t1", "w1", TaskCompleted, 1)
	first.Diff = proto.WorkDiff{Files: 2}
	again := worker("t2", "w1", TaskWorking, 2)
	st := goalState(g, first, again)
	st.Task = &again
	d, _ := decide(st, NewCommand("s", CmdDelegateSettle, "p", TaskPayload{TaskID: "t2", Status: TaskCompleted}))
	if len(d.Goals) != 1 || d.Goals[0].Edits != 1 {
		t.Fatalf("a revert left checks fresh: %+v", d.Goals)
	}
}

func TestACheckRecordedBeforeAnEditInTheSameMillisecondIsStale(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Works", Verify: true})
	g, _ = onGoal(t, goalState(g), CmdGoalCheck, GoalPayload{Criterion: "c1", Check: Check{Status: CheckPassed, How: "t", Evidence: "ok", Revision: "a"}})
	done := worker("t1", "w1", TaskWorking, 1)
	st := goalState(g, done)
	st.Task = &done
	d, _ := decide(st, NewCommand("s", CmdDelegateSettle, "p", TaskPayload{TaskID: "t1", Status: TaskCompleted, Diff: proto.WorkDiff{Files: 1}}))
	if len(d.Goals) != 1 || d.Goals[0].Met(d.Goals[0].Criteria[0]) {
		t.Fatalf("a check from before the edit still holds: %+v", d.Goals)
	}
}

func TestStoppingABotWithdrawsAQueuedHandOffAndSettlesIt(t *testing.T) {
	st := parentState("working", 0)
	st.Queue = []QueueEntry{{ID: "q", State: EntryPending, Origin: OriginHandoff, Refs: []string{"h1"}}}
	d, err := decide(st, NewCommand("stop", CmdSessionStop, "p", nil))
	if err != nil {
		t.Fatal(err)
	}
	if !slices.ContainsFunc(d.Follow, func(c Command) bool { return c.Kind == CmdDelegateCancel && strings.Contains(string(c.Payload), "h1") }) {
		t.Fatalf("the hand-off was withdrawn without settling: %+v", d.Follow)
	}
}

func TestAHandOffResendsTheGoalsOtherTasks(t *testing.T) {
	g := openGoal(0)
	st := goalState(g, worker("t1", "w1", TaskWorking, 1))
	st.Hop.Target = "bot_qa"
	d, err := decide(st, NewCommand("h", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Take it", Bot: "QA", Goal: g.ID}))
	if err != nil || !slices.ContainsFunc(d.Delegations, func(x Delegation) bool { return x.TaskID == "t1" }) {
		t.Fatalf("t1 not resent: %+v, %v", d.Delegations, err)
	}
}

func TestAGoalSkipsAHandOffCancelledWhileALaterOneHeldIt(t *testing.T) {
	g := openGoal(0)
	g.Owner = "bot_c"
	g.History = []GoalEvent{{From: "bot_pm", To: "bot_b", Task: "h1"}, {From: "bot_b", To: "bot_c", Task: "h2"}}
	cancelled := Delegation{TaskID: "h1", ChildID: "s_b", ParentID: "p", BotID: "bot_b", Status: TaskCancelled, Isolation: IsolationHome, Goal: g.ID}
	failing := Delegation{TaskID: "h2", ChildID: "s_c", ParentID: "s_b", BotID: "bot_c", Status: TaskWorking, Isolation: IsolationHome, Goal: g.ID}
	st := goalState(g, cancelled, failing)
	st.Task = &failing
	d, err := decide(st, NewCommand("f", CmdDelegateFailed, "s_b", TaskPayload{TaskID: "h2"}))
	if err != nil || len(d.Goals) != 1 || d.Goals[0].Owner != "bot_pm" {
		t.Fatalf("after the later hand-off failed: %+v, %v", d.Goals, err)
	}
}

func TestARunStartedBeforeACorrectionIsNotTheCorrection(t *testing.T) {
	g := openGoal(1, CriterionSpec{Text: "Works"})
	g.Attempts = []Attempt{{Task: "t1", Criterion: "c1", At: 5}}
	g.Criteria[0].Checks = []Check{{Status: CheckPassed, How: "t", Evidence: "ok", Revision: "a"}}
	_, err := onGoal(t, goalState(g, worker("t1", "w1", TaskCompleted, 1), worker("t2", "w1", TaskCompleted, 3)), CmdGoalUpdate, GoalPayload{State: GoalDone})
	refusedWith(t, err, CodeConflict)
}

func TestAGoalGoesBackPastEveryHandOffAFailureSkipped(t *testing.T) {
	g := openGoal(0)
	g.Owner = "bot_d"
	g.History = []GoalEvent{{From: "bot_pm", To: "bot_b", Task: "h1"}, {From: "bot_b", To: "bot_c", Task: "h2"}, {From: "bot_c", To: "bot_d", Task: "h3"}}
	h := func(id, from, to, status string) Delegation {
		return Delegation{TaskID: id, ChildID: "s_" + to, ParentID: "s_" + from, BotID: to, Status: status, Isolation: IsolationHome, Goal: g.ID}
	}
	h1, h2, h3 := h("h1", "pm", "bot_b", TaskWorking), h("h2", "b", "bot_c", TaskCancelled), h("h3", "c", "bot_d", TaskWorking)
	st := goalState(g, h1, h2, h3)
	st.Task = &h3
	d, err := decide(st, NewCommand("f3", CmdDelegateFailed, "s_c", TaskPayload{TaskID: "h3"}))
	if err != nil || len(d.Goals) != 1 || d.Goals[0].Owner != "bot_b" {
		t.Fatalf("after h3 failed: %+v, %v", d.Goals, err)
	}
	st = goalState(d.Goals[0], h1, h2, h3)
	st.Task, st.Subtree = &h1, []Delegation{h1}
	d, err = decide(st, NewCommand("c1", CmdDelegateCancel, "p", TaskPayload{TaskID: "h1"}))
	if err != nil || len(d.Goals) != 1 || d.Goals[0].Owner != "bot_pm" {
		t.Fatalf("after h1 was cancelled: %+v, %v", d.Goals, err)
	}
}

func TestDoneInsideAHandOffThatFailsIsOpenAgain(t *testing.T) {
	g := openGoal(0)
	g.Owner, g.State = "bot_qa", GoalDone
	g.History = []GoalEvent{{From: "bot_pm", To: "bot_qa", Task: "h1"}}
	h := Delegation{TaskID: "h1", ChildID: "s_qa", ParentID: "p", BotID: "bot_qa", Status: TaskWorking, Isolation: IsolationHome, Goal: g.ID}
	st := goalState(g, h)
	st.Task, st.Subtree = &h, []Delegation{h}
	d, err := decide(st, NewCommand("c", CmdDelegateCancel, "p", TaskPayload{TaskID: "h1"}))
	if err != nil || len(d.Goals) != 1 || d.Goals[0].Owner != "bot_pm" || d.Goals[0].State != GoalOpen {
		t.Fatalf("after the hand-off was stopped: %+v, %v", d.Goals, err)
	}
}

func TestAGoalIsNotHandedToABotOnAnotherComputer(t *testing.T) {
	g := openGoal(0)
	st := goalState(g)
	st.Hop.Target, st.Hop.Away = "bot_qa", true
	d, err := decide(st, NewCommand("h", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Take it", Bot: "QA", Goal: g.ID}))
	refusedWith(t, err, CodeConflict)
	if len(d.Goals) != 0 {
		t.Fatalf("the goal moved: %+v", d.Goals)
	}
}

func TestCancellingARunningWorkerStalesChecks(t *testing.T) {
	g := openGoal(0, CriterionSpec{Text: "Works", Verify: true})
	running := worker("t1", "w1", TaskWorking, 1)
	queued := worker("t2", "", TaskQueued, 2)
	for _, c := range []struct {
		task Delegation
		want int
	}{{running, 1}, {queued, 0}} {
		st := goalState(g, c.task)
		st.Task, st.Subtree = &c.task, []Delegation{c.task}
		d, err := decide(st, NewCommand("c", CmdDelegateCancel, "p", TaskPayload{TaskID: c.task.TaskID}))
		if err != nil {
			t.Fatal(err)
		}
		edits := 0
		if len(d.Goals) > 0 {
			edits = d.Goals[0].Edits
		}
		if edits != c.want {
			t.Fatalf("%s: edits %d, want %d", c.task.TaskID, edits, c.want)
		}
	}
}
