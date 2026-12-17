package orch

import (
	"fmt"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// heldWorker is a worker of a bot whose owner starts each one, and the state right after it was asked for.
func heldWorker(t *testing.T) (State, Delegation) {
	t.Helper()
	st := botState(0, "bot_pm")
	st.Hop.AskStart = true
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Build the form", Mode: "wait"}))
	if err != nil || len(d.Effects) != 0 {
		t.Fatalf("asked for: %+v, %v", d, err)
	}
	st.Children = []Delegation{d.Delegations[0]}
	return st, d.Delegations[0]
}

func TestABotsWorkerIsHeldUntilItsOwnerStartsItThenTakesAFreeSlot(t *testing.T) {
	st, task := heldWorker(t)
	if task.Status != TaskQueued || !task.AwaitsStart || task.Mode != "async" {
		t.Fatalf("held = %+v", task)
	}
	if d, err := decide(st, Command{Kind: CmdDelegatePump, Session: "p"}); err != nil || len(d.Effects) != 0 {
		t.Fatalf("a free slot started it: %+v, %v", d, err)
	}
	st.Task = &task
	d, err := decide(st, NewCommand("s", CmdDelegateStart, "p", TaskPayload{TaskID: task.TaskID}))
	if err != nil || len(d.Delegations) != 1 || d.Delegations[0].AwaitsStart || len(d.Follow) != 1 {
		t.Fatalf("started: %+v, %v", d, err)
	}
	// The chat may not be back yet after a restart, so only its run says it is a bot's.
	st.Children, st.Session.Bot = d.Delegations, ""
	d, err = decide(st, d.Follow[0])
	if err != nil || len(d.Effects) != 1 || d.Delegations[0].Status != TaskStarting || !launchPayload(t, d.Effects[0]).FromBot {
		t.Fatalf("pumped: %+v, %v", d, err)
	}
	st.Task = &d.Delegations[0]
	if d, err := decide(st, NewCommand("again", CmdDelegateStart, "p", TaskPayload{TaskID: task.TaskID})); err != nil || len(d.Delegations) != 0 {
		t.Fatalf("a second Start: %+v, %v", d, err)
	}
}

func TestAHeldWorkerItsOwnerStopsIsToldToItsBot(t *testing.T) {
	st, task := heldWorker(t)
	st.Task, st.Subtree = &task, []Delegation{task}
	d, err := decide(st, NewCommand("s", CmdDelegateCancel, "p", TaskPayload{TaskID: task.TaskID, Error: "not now", Stopped: true}))
	if err != nil || len(d.Delegations) != 1 || d.Delegations[0].Status != TaskCancelled || d.Delegations[0].Error != "not now" || d.Delegations[0].Delivery != DeliverPending {
		t.Fatalf("%+v, %v", d, err)
	}
}

func TestAHandOffWaitsForNobodysStart(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Hop.AskStart, st.Hop.Target = true, "bot_qa"
	d, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "Test it", Bot: "QA"}))
	if err != nil || d.Delegations[0].AwaitsStart || len(d.Effects) != 1 {
		t.Fatalf("%+v, %v", d, err)
	}
}

func TestABotsWorkerGoesOnlyToOneOfTheBotsProjects(t *testing.T) {
	st := botState(0, "bot_pm")
	st.Hop.Projects = []string{"/work/site", "/work/api"}
	for project, ok := range map[string]bool{"": true, "/work/api": true, "/work/other": false, "/work/site/sub": false} {
		_, err := decide(st, NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "claude", Brief: "x", Project: project}))
		if ok != (err == nil) || !ok && (AsFailure(err).Code != CodeInvalid || !strings.Contains(err.Error(), "/work/site or /work/api")) {
			t.Errorf("%q: %v", project, err)
		}
	}
}

// worked is a store whose task ran in kid from 10 to 20, where kid's items are items.
func worked(t *testing.T, status string, items ...proto.Item) (*Store, Delegation) {
	t.Helper()
	s := openTest(t)
	putSession(t, s, Session{ID: "kid", Agent: "claude", Status: "done"})
	k := NewSink(s)
	for i, it := range items {
		it.ID, it.Seq = fmt.Sprint("i", i), int64(i+1)
		k.Item("kid", 1, it)
	}
	k.Close()
	return s, Delegation{TaskID: "t", ChildID: "kid", Status: status, CreatedAt: 10, SettledAt: 20}
}

func texts(steps []proto.WorkStep) string {
	var out []string
	for _, s := range steps {
		out = append(out, s.Text+" "+s.State)
	}
	return strings.Join(out, ", ")
}

func TestAWorkersStepsAreItsTaskListAroundTheOneItIsOn(t *testing.T) {
	list := func(done int) proto.Item {
		var tasks []proto.TaskItem
		for i := range 8 {
			status := "pending"
			if i < done {
				status = "completed"
			} else if i == done {
				status = "in_progress"
			}
			tasks = append(tasks, proto.TaskItem{Text: fmt.Sprint("s", i+1), Status: status})
		}
		return proto.Item{Kind: "tasks", Ts: 15, Tasks: tasks}
	}
	for _, c := range []struct {
		name, status string
		done         int
		want         string
		earlier      int
	}{
		{"just started", TaskWorking, 0, "s1 cur, s2 todo", 0},
		{"well in", TaskWorking, 5, "s3 done, s4 done, s5 done, s6 cur, s7 todo", 2},
		{"done", TaskCompleted, 8, "s4 done, s5 done, s6 done, s7 done, s8 done", 3},
		{"failed on one", TaskFailed, 7, "s4 done, s5 done, s6 done, s7 done, s8 fail", 3},
	} {
		s, task := worked(t, c.status, list(0), list(c.done))
		if steps, earlier, total := s.Work(task); texts(steps) != c.want || earlier != c.earlier || total != 8 {
			t.Errorf("%s: %s, %d earlier of %d", c.name, texts(steps), earlier, total)
		}
	}
}

func TestAWorkerWithNoTaskListShowsTheToolsItRanForThisTask(t *testing.T) {
	call := func(ts int64, command, parent string) proto.Item {
		return proto.Item{Kind: "tool", Ts: ts, ParentToolUseID: parent, Call: &proto.ToolCall{Name: "Bash", Status: "ok", Detail: proto.ToolDetail{Kind: "shell", Command: command}}}
	}
	s, task := worked(t, TaskCompleted, call(5, "before", ""), call(11, "one", ""), call(12, "a sub-agent's", "x"), call(13, "two", ""),
		call(14, "three", ""), call(15, "four", ""), call(16, "five", ""), call(17, "six", ""), call(21, "after", ""))
	if steps, earlier, total := s.Work(task); texts(steps) != "two done, three done, four done, five done, six done" || earlier != 1 || total != 6 {
		t.Fatalf("%s, %d earlier of %d", texts(steps), earlier, total)
	}
}

func TestACommandThatFailedIsAFailedStepThoughTheWorkerWentOn(t *testing.T) {
	call := func(ts int64, status string) proto.Item {
		return proto.Item{Kind: "tool", Ts: ts, Call: &proto.ToolCall{Name: "Bash", Status: status, Detail: proto.ToolDetail{Kind: "shell", Command: "go test"}}}
	}
	s, task := worked(t, TaskWorking, call(11, "error"), call(12, "ok"), call(13, "running"))
	if steps, _, _ := s.Work(task); texts(steps) != "go test fail, go test done, go test cur" {
		t.Fatal(texts(steps))
	}
}

func TestAnAskOfAWorkerTellsItsTasksClients(t *testing.T) {
	st := parentState("working", 0)
	task := Delegation{TaskID: "t", ParentID: "p", ChildID: "kid", Status: TaskWorking}
	st.Task = &task
	d, err := decide(st, NewCommand("o", CmdRequestOpen, "kid", RequestPayload{RequestID: "r", Kind: "permission"}))
	if err != nil || len(d.Delegations) != 1 || d.Delegations[0] != task {
		t.Fatalf("opened: %+v, %v", d, err)
	}
	st.Request = &d.Requests[0]
	if d, err = decide(st, NewCommand("c", CmdRequestClose, "kid", RequestPayload{RequestID: "r"})); err != nil || len(d.Delegations) != 1 {
		t.Fatalf("closed: %+v, %v", d, err)
	}
}

func TestTheAsksLeftOpenByAStopAreGoneAndAnsweredOnesStay(t *testing.T) {
	s := openTest(t)
	putSession(t, s, Session{ID: "home", Agent: "claude", Status: "done"})
	if err := s.MarkHome("home", "bot_pm", 1); err != nil {
		t.Fatal(err)
	}
	putSession(t, s, Session{ID: "worker", Agent: "claude", Status: "done"})
	ls := proto.ToolDetail{Kind: "shell", Command: "ls"}
	k := NewSink(s)
	k.Item("worker", 1, proto.Item{ID: "a", Seq: 1, Kind: "ask", Ask: &proto.Ask{RequestID: "worker-ask", Detail: ls}})
	k.Item("home", 1, proto.Item{ID: "a", Seq: 1, Kind: "ask", Ask: &proto.Ask{RequestID: "r1", Detail: ls, Of: &proto.AskPlace{N: 1, Total: 2}}})
	k.Item("home", 1, proto.Item{ID: "b", Seq: 2, Kind: "ask", Ask: &proto.Ask{RequestID: "r2", Detail: ls, Answer: proto.AnswerOnce}})
	k.Item("home", 1, proto.Item{ID: "c", Seq: 3, Kind: "handoff", Handoff: &proto.Handoff{TaskID: "t", State: proto.HandoffWorking}})
	k.Close()
	if err := s.DropAsks(); err != nil {
		t.Fatal(err)
	}
	worker, err := s.queryItems(`SELECT body FROM items WHERE session_id = 'worker'`)
	if err != nil || len(worker) != 1 || worker[0].Ask.Answer != proto.AnswerGone {
		t.Fatalf("worker asks: %+v, %v", worker, err)
	}
	if err := s.EndHandoff("home", "t", proto.HandoffDone); err != nil {
		t.Fatal(err)
	}
	items, err := s.queryItems(`SELECT body FROM items WHERE session_id = 'home' ORDER BY seq`)
	if err != nil || len(items) != 3 || items[0].Ask.Answer != proto.AnswerGone || items[0].Ask.Of != nil || items[1].Ask.Answer != proto.AnswerOnce || items[2].Handoff.State != proto.HandoffDone {
		t.Fatalf("%+v, %v", items, err)
	}
}

func TestThePumpLoadsWhoseBotTheParentIs(t *testing.T) {
	e, _ := botEngine(t)
	asked := 0
	e.Bots = func(string, string) Hop {
		asked++
		return Hop{Caller: &botstore.Run{ID: "run_pm", BotID: "bot_pm"}}
	}
	if _, err := e.Dispatch(Command{Kind: CmdDelegatePump, Session: "p"}); err != nil || asked != 1 {
		t.Fatalf("asked %d times, %v", asked, err)
	}
}

func TestWorkerWaitReadsTheInterruptedResultOfItsOwnTurn(t *testing.T) {
	s := openTest(t)
	execAll(t, s,
		`INSERT INTO turns (id,session_id,state,started_at,results_before) VALUES (1,'child','completed',1,0),(2,'child','completed',2,1)`,
		`INSERT INTO items (session_id,item_id,seq,epoch,kind,parent_tool,body,ts) VALUES
		 ('child','nested',1,0,'result','tool','{"ok":true}',0),
		 ('child','first',2,0,'result','','{"ok":false,"error":"interrupted"}',1),
		 ('child','next',3,0,'result','','{"ok":true}',2)`)
	e := Engine{store: s, ctx: t.Context()}
	if first, next := e.awaitTurnEnd("child", 1), e.awaitTurnEnd("child", 2); first != "interrupted" || next != "" {
		t.Fatalf("results = %q, %q", first, next)
	}
}
