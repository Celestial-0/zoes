package orch

import (
	"encoding/json"
	"fmt"
	"testing"
	"time"

	"pocketd/internal/proto"
)

func putTasks(t *testing.T, s *Store, ts ...Delegation) {
	t.Helper()
	if err := s.Tx(func(tx *Tx) error {
		for _, d := range ts {
			if err := putDelegation(tx, d); err != nil {
				return err
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func openAsk(t *testing.T, s *Store, id, session, kind string, payload any, at int64) {
	t.Helper()
	b, _ := json.Marshal(payload)
	if _, err := s.db.Exec(`INSERT INTO requests (id, session_id, kind, payload, state, created_at) VALUES (?, ?, ?, ?, 'open', ?)`, id, session, kind, string(b), at); err != nil {
		t.Fatal(err)
	}
}

func groups(ts []InboxTask) map[string]string {
	out := map[string]string{}
	for _, t := range ts {
		out[t.TaskID] = t.Group
	}
	return out
}

func TestAnInboxGroupsWorkersAndLeavesOutHandOffsAndOtherBots(t *testing.T) {
	s := openTest(t)
	putTasks(t, s,
		Delegation{TaskID: "held", ParentID: "home", Status: TaskQueued, AwaitsStart: true, CreatedAt: 1},
		Delegation{TaskID: "slot", ParentID: "home", Status: TaskQueued, CreatedAt: 2},
		Delegation{TaskID: "asking", ParentID: "home", ChildID: "w1", Status: TaskWorking, CreatedAt: 3},
		Delegation{TaskID: "busy", ParentID: "old-home", ChildID: "w2", Status: TaskWorking, CreatedAt: 4},
		Delegation{TaskID: "ok", ParentID: "home", ChildID: "w3", Status: TaskCompleted, CreatedAt: 5, SettledAt: 6},
		Delegation{TaskID: "bad", ParentID: "home", ChildID: "w4", Status: TaskFailed, CreatedAt: 7, SettledAt: 8},
		Delegation{TaskID: "stop", ParentID: "home", Status: TaskCancelled, CreatedAt: 9, SettledAt: 10},
		Delegation{TaskID: "handoff", ParentID: "home", ChildID: "other-home", BotID: "bot-2", Isolation: IsolationHome, Status: TaskWorking, CreatedAt: 11},
		Delegation{TaskID: "theirs", ParentID: "another-bot", Status: TaskQueued, CreatedAt: 12},
	)
	openAsk(t, s, "r1", "w1", "permission", Permission{Command: "make deploy"}, 3)
	openAsk(t, s, "r2", "w1", "question", map[string]any{"question": "Which?"}, 4)
	ts, err := s.Workers([]string{"home", "old-home"})
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{"held": proto.TaskNeeds, "asking": proto.TaskNeeds, "busy": proto.TaskWorking, "slot": proto.TaskTodo,
		"ok": proto.TaskDone, "bad": proto.TaskFailed, "stop": proto.TaskStopped}
	if got := groups(ts); fmt.Sprint(got) != fmt.Sprint(want) {
		t.Fatalf("groups = %v, want %v", got, want)
	}
	counts, page, next, err := InboxPage(ts, "bot-1", "", "", 0)
	if err != nil || next != "" || counts != (proto.TaskCounts{Needs: 2, Working: 1, Todo: 1, Done: 1, Failed: 1, Stopped: 1}) {
		t.Fatalf("counts = %+v, next %q, %v", counts, next, err)
	}
	var order []string
	for _, p := range page {
		order = append(order, p.TaskID)
	}
	if fmt.Sprint(order) != "[asking held busy slot ok bad stop]" {
		t.Fatalf("order = %v", order)
	}
	rows := s.Rows(page)
	if rows[0].Preview != "Wants to run make deploy" || rows[1].Preview != "Start a worker on this?" || rows[3].Preview != "Waiting for a worker slot" || rows[2].Preview != "Starting" {
		t.Fatalf("rows = %+v", rows)
	}
}

func TestMoreThanAPageOfTasksPagesWithoutLosingOrRepeatingOne(t *testing.T) {
	s := openTest(t)
	var ts []Delegation
	for i := range 230 {
		ts = append(ts, Delegation{TaskID: fmt.Sprintf("t%03d", i), ParentID: "home", Status: TaskCompleted, CreatedAt: int64(i / 3), SettledAt: 1000})
	}
	putTasks(t, s, ts...)
	all, err := s.Workers([]string{"home"})
	if err != nil {
		t.Fatal(err)
	}
	seen, cursor, pages := map[string]bool{}, "", 0
	for {
		counts, page, next, err := InboxPage(all, "bot-1", proto.TaskDone, cursor, 100)
		if err != nil || counts.Done != 230 {
			t.Fatalf("page %d: counts %+v, %v", pages, counts, err)
		}
		for _, p := range page {
			if seen[p.TaskID] {
				t.Fatalf("%s twice", p.TaskID)
			}
			seen[p.TaskID] = true
		}
		pages++
		if next == "" {
			break
		}
		cursor = next
	}
	if len(seen) != 230 || pages != 3 {
		t.Fatalf("saw %d in %d pages", len(seen), pages)
	}
	if _, _, _, err := InboxPage(all, "bot-2", proto.TaskDone, cursor, 100); err == nil {
		t.Fatal("another bot's cursor was taken")
	}
	if _, _, _, err := InboxPage(all, "bot-1", proto.TaskNeeds, cursor, 100); err == nil {
		t.Fatal("another filter's cursor was taken")
	}
}

func TestACommentSentAgainIsSavedOnceAndAReusedIDIsRefused(t *testing.T) {
	s := openTest(t)
	c := proto.TaskComment{ID: "c1", AuthorKind: proto.AuthorOwner, AuthorID: "owner", Text: "Keep the old endpoint", CreatedAt: 5}
	first, added, err := s.PutComment("task1", c)
	if err != nil || !added {
		t.Fatalf("%+v %v %v", first, added, err)
	}
	c.CreatedAt = 9
	again, added, err := s.PutComment("task1", c)
	if err != nil || added || again.CreatedAt != 5 {
		t.Fatalf("again = %+v %v %v", again, added, err)
	}
	c.Text = "Something else"
	if _, _, err := s.PutComment("task1", c); AsFailure(err).Code != CodeConflict {
		t.Fatalf("reused id: %v", err)
	}
	if _, _, err := s.PutComment("task1", proto.TaskComment{ID: "c2", AuthorKind: proto.AuthorOwner, AuthorID: "owner", Text: "   "}); err == nil {
		t.Fatal("a blank comment was saved")
	}
	if n, _ := s.CommentCount("task1"); n != 1 {
		t.Fatalf("count = %d", n)
	}
}

func TestCommentsPageNewestFirst(t *testing.T) {
	s := openTest(t)
	for i := range 5 {
		s.PutComment("task1", proto.TaskComment{ID: fmt.Sprintf("c%d", i), AuthorKind: proto.AuthorBot, AuthorID: "bot-1", Text: "hi", CreatedAt: int64(i / 2)})
	}
	var got []string
	cursor := ""
	for {
		page, next, err := s.Comments("task1", "bot-1\x00task1", cursor, 2)
		if err != nil {
			t.Fatal(err)
		}
		for _, c := range page {
			got = append(got, c.ID)
		}
		if next == "" {
			break
		}
		cursor = next
	}
	if fmt.Sprint(got) != "[c4 c3 c2 c1 c0]" {
		t.Fatalf("comments = %v", got)
	}
}

func TestPruneDropsTheCommentsOfTheTasksItDrops(t *testing.T) {
	s := openTest(t)
	now := time.Now()
	old := now.Add(-16 * 24 * time.Hour).UnixMilli()
	if _, err := s.db.Exec(`INSERT INTO sessions (id, closed_at) VALUES ('gone', ?), ('open', 0)`, old); err != nil {
		t.Fatal(err)
	}
	putTasks(t, s, Delegation{TaskID: "t-gone", ParentID: "gone", Status: TaskCompleted}, Delegation{TaskID: "t-open", ParentID: "open", Status: TaskCompleted})
	for _, task := range []string{"t-gone", "t-open"} {
		s.PutComment(task, proto.TaskComment{ID: "c", AuthorKind: proto.AuthorOwner, AuthorID: "owner", Text: "hi"})
	}
	if err := s.Prune(now); err != nil {
		t.Fatal(err)
	}
	if n, _ := s.CommentCount("t-gone"); n != 0 {
		t.Fatalf("comments of a pruned task = %d", n)
	}
	if n, _ := s.CommentCount("t-open"); n != 1 {
		t.Fatalf("comments of a kept task = %d", n)
	}
	if err := s.DropComments([]string{"open"}); err != nil {
		t.Fatal(err)
	}
	if n, _ := s.CommentCount("t-open"); n != 0 {
		t.Fatalf("comments of a deleted bot's task = %d", n)
	}
}

func TestActivityShowsEveryStepOnlyFromTheTasksOwnTimeAndPages(t *testing.T) {
	s := openTest(t)
	if _, err := s.db.Exec(`INSERT INTO sessions (id, branch, created_at) VALUES ('w1', 'fix', 10)`); err != nil {
		t.Fatal(err)
	}
	task := Delegation{TaskID: "task1", ParentID: "home", ChildID: "w1", Agent: "claude", Brief: "Fix it", Status: TaskCompleted, Summary: "Fixed\n\n- Uploads", CreatedAt: 10, SettledAt: 100}
	putTasks(t, s, task)
	items := []proto.Item{
		{ID: "before", Ts: 5, Kind: "tool", Call: &proto.ToolCall{Name: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "old work"}, Status: "done"}},
		{ID: "l1", Ts: 20, Kind: "tasks", Tasks: []proto.TaskItem{{Text: "a", Status: "in_progress"}, {Text: "b", Status: "pending"}}},
		{ID: "l2", Ts: 30, Kind: "tasks", Tasks: []proto.TaskItem{{Text: "a", Status: "completed"}, {Text: "b", Status: "in_progress"}}},
		{ID: "e1", Ts: 40, Kind: "tool", Call: &proto.ToolCall{Name: "Edit", Detail: proto.ToolDetail{Kind: "edit", Path: "src/a.go", Input: json.RawMessage(`{"secret":1}`)}, Status: "done"}},
		{ID: "after", Ts: 200, Kind: "tool", Call: &proto.ToolCall{Name: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: "next task"}, Status: "done"}},
	}
	if err := s.Tx(func(tx *Tx) error {
		for i, it := range items {
			it.Seq = int64(i + 1)
			if err := putItem(tx, "w1", 1, it); err != nil {
				return err
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	openAsk(t, s, "r1", "w1", "permission", Permission{Command: "make test"}, 50)
	events, err := s.Activity(task, []proto.TaskComment{{ID: "c1", AuthorKind: proto.AuthorOwner, Text: "hi", CreatedAt: 60}})
	if err != nil {
		t.Fatal(err)
	}
	var ids []string
	cursor := ""
	for {
		page, next, err := PageEvents(events, "bot-1\x00task1", cursor, 3)
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range page {
			ids = append(ids, e.ID)
			if e.ID == "tool:e1" && (e.File != "src/a.go" || e.Title != "Edit a.go") {
				t.Fatalf("edit event = %+v", e)
			}
			if e.Kind == proto.EventDone && e.Text != task.Summary {
				t.Fatalf("formatted summary = %q", e.Text)
			}
			if e.ID == "ask:r1" && (e.RequestID != "r1" || e.Result != "open") {
				t.Fatalf("ask event = %+v", e)
			}
		}
		if next == "" {
			break
		}
		cursor = next
	}
	want := "[task:task1:done comment:c1 ask:r1 tool:e1 step:l2:1 step:l2:0 step:l1:0 task:task1:started task:task1:created]"
	if fmt.Sprint(ids) != want {
		t.Fatalf("events = %v\nwant %s", ids, want)
	}
	steps := s.Steps(task)
	if len(steps) != 2 || steps[0].State != "done" || steps[1].State != "done" {
		t.Fatalf("steps = %+v", steps)
	}
}

func TestTaskInboxHistoryCoversAllRetainedItems(t *testing.T) {
	calls := make([]proto.Item, 2011)
	for n := range calls {
		calls[n] = proto.Item{Kind: "tool", Ts: 13, Call: &proto.ToolCall{Name: "Bash", Status: "ok", Detail: proto.ToolDetail{Kind: "shell", Command: fmt.Sprintf("step-%04d", n)}}}
	}
	s, d := worked(t, TaskCompleted, calls...)
	events, err := s.Activity(d, nil)
	if err != nil {
		t.Fatal(err)
	}
	got := map[string]bool{}
	for cursor := ""; ; {
		page, next, err := PageEvents(events, "mybot/task", cursor, 100)
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range page {
			if e.Kind == "tool" {
				got[e.Title] = true
			}
		}
		if next == "" {
			break
		}
		cursor = next
	}
	if len(got) != len(calls) {
		t.Errorf("only %d/%d retained operations are reachable", len(got), len(calls))
	}
}
func TestSharedWorkerItemIsNotAttributedTwice(t *testing.T) {
	s, d := worked(t, TaskCompleted, proto.Item{Kind: "tool", Ts: 20, Call: &proto.ToolCall{Name: "Bash", Status: "ok", Detail: proto.ToolDetail{Kind: "shell", Command: "ambiguous"}}})
	d2 := d
	d2.TaskID = "followup"
	d2.CreatedAt = 20
	d2.SettledAt = 50
	putTasks(t, s, d, d2)
	for _, task := range []Delegation{d, d2} {
		events, err := s.Activity(task, nil)
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range events {
			if e.Title == "ambiguous" {
				t.Errorf("%s assigned shared operation with no turn attribution", task.TaskID)
			}
		}
	}
}

func TestActivityRecordsTheChoiceAtResolutionTime(t *testing.T) {
	s := openTest(t)
	task := Delegation{TaskID: "work", ChildID: "worker", Status: TaskWorking, CreatedAt: 10}
	putTasks(t, s, task)
	openAsk(t, s, "q", "worker", "question", json.RawMessage(`{"questions":[{"question":"Where?","options":[{"label":"Here"},{"label":"There"}]}]}`), 20)
	e := NewEngine(s, &fakeEffector{})
	e.Now = func() time.Time { return time.UnixMilli(35) }
	if _, err := e.Dispatch(NewCommand("", CmdRequestClose, "worker", RequestPayload{RequestID: "q", Decision: proto.AnswerOnce, Answers: map[string]string{"Where?": "There"}})); err != nil {
		t.Fatal(err)
	}
	events, err := s.Activity(task, nil)
	if err != nil {
		t.Fatal(err)
	}
	found := false
	for _, event := range events {
		switch event.ID {
		case "ask:q":
			if event.Time != 20 || event.Text != "Here · There" {
				t.Fatalf("choices = %+v", event)
			}
		case "answer:q":
			found = event.Time == 35 && event.Text == "There"
		}
	}
	if !found {
		t.Fatalf("missing choice in %+v", events)
	}
}
