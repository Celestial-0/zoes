package timeline

import (
	"encoding/json"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func str(s string) *string { return &s }

func TestStreamingPreservesEarlierSnapshotsAndInterleavedDrafts(t *testing.T) {
	tl := New()
	send := func(kind, draft, text string) proto.Item {
		t.Helper()
		got, ok := tl.Apply(Event{Kind: kind, Draft: draft, Text: text}, 1)
		if !ok {
			t.Fatal(kind)
		}
		return got
	}
	send("assistant_draft", "a", "a")
	earlier := send("assistant_draft", "a", "b")
	send("thinking_draft", "b", "c")
	send("thinking_draft", "b", "d")
	if got := send("assistant_draft", "a", "🥳"); got.Text != "ab🥳" {
		t.Fatal(got.Text)
	}
	if got := send("thinking_draft", "b", "e"); got.Text != "cde" {
		t.Fatal(got.Text)
	}
	final := send("assistant_text", "", "revised")
	if final.ID != earlier.ID || final.Text != "revised" {
		t.Fatal(final.Text)
	}
	tl.Clear()
	send("assistant_text", "", "z")
	if got := send("assistant_text", "", "y"); got.Text != "zy" {
		t.Fatal(got.Text)
	}
	if earlier.Text != "ab" || final.Text != "revised" {
		t.Fatal("an earlier snapshot changed")
	}
}

func TestTextMergesUntilSomethingElseArrives(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "assistant_text", Text: "a"}, 1)
	it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "b"}, 2)
	if it.Seq != 1 || it.Text != "ab" {
		t.Fatalf("merge: %+v", it)
	}
	tl.Apply(Event{Kind: "thinking", Text: "hm"}, 3)
	it, _ = tl.Apply(Event{Kind: "assistant_text", Text: "c"}, 4)
	if it.Seq != 3 || it.ID != "i3" || it.Text != "c" {
		t.Fatalf("new item after thinking: %+v", it)
	}
}

func TestToolEndUpdatesTheStartItemWithoutMutatingIt(t *testing.T) {
	tl := New()
	start, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"ls"}`)}, 10)
	end, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true, Output: str("a.go")}, 15)
	if !ok || end.Seq != start.Seq || end.Call.Status != "ok" || *end.Call.Output != "a.go" || *end.Call.DurationMs != 5 {
		t.Fatalf("%+v", end.Call)
	}
	if start.Call.Status != "running" {
		t.Fatal("published start item was mutated")
	}
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "unknown"}, 16); ok {
		t.Fatal("unknown tool_end produced an item")
	}
}

func TestTodoWriteBecomesTasksAndSwallowsItsResult(t *testing.T) {
	tl := New()
	it, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "TodoWrite", Input: json.RawMessage(`{"todos":[{"content":"x","status":"in_progress"},{"content":"y","status":"weird"}]}`)}, 1)
	if it.Kind != "tasks" || it.Tasks[0].Status != "in_progress" || it.Tasks[1].Status != "pending" {
		t.Fatalf("%+v", it)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true}, 2); ok {
		t.Fatal("folded tool_end produced an item")
	}
}

func TestClaudesTaskToolsBecomeTasks(t *testing.T) {
	tl := New()
	create := func(id, subject, out string) (proto.Item, bool) {
		tl.Apply(Event{Kind: "tool_start", ToolUseID: id, Name: "TaskCreate", Input: json.RawMessage(`{"subject":"` + subject + `","description":"d","activeForm":"a"}`)}, 1)
		return tl.Apply(Event{Kind: "tool_end", ToolUseID: id, OK: true, Output: str(out)}, 2)
	}
	update := func(id, input string) (proto.Item, bool) {
		if it, ok := tl.Apply(Event{Kind: "tool_start", ToolUseID: id, Name: "TaskUpdate", Input: json.RawMessage(input)}, 3); ok {
			t.Fatalf("TaskUpdate start produced %+v", it)
		}
		return tl.Apply(Event{Kind: "tool_end", ToolUseID: id, OK: true, Output: str("Updated task status")}, 4)
	}
	create("c1", "read", "Task #1 created successfully: read")
	create("c2", "fix", "Task #2 created successfully: fix")
	it, _ := create("c3", "ship", "Task #3 created successfully: ship")
	if want := []proto.TaskItem{{ID: "1", Text: "read", Status: "pending"}, {ID: "2", Text: "fix", Status: "pending"}, {ID: "3", Text: "ship", Status: "pending"}}; it.Kind != "tasks" || !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("after creates: %+v", it)
	}
	update("u1", `{"taskId":"1","status":"completed"}`)
	update("u2", `{"taskId":"2","status":"in_progress","subject":"fix it"}`)
	it, _ = update("u3", `{"taskId":"3","status":"deleted"}`)
	if want := []proto.TaskItem{{ID: "1", Text: "read", Status: "completed"}, {ID: "2", Text: "fix it", Status: "in_progress"}}; it.Kind != "tasks" || !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("after updates: %+v", it)
	}
}

func TestATaskUpdateThatChangesNothingShownAddsNoTasks(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "c1", Name: "TaskCreate", Input: json.RawMessage(`{"subject":"read"}`)}, 1)
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "c1", OK: true, Output: str("Task #1 created successfully: read")}, 2)
	for _, input := range []string{`{"taskId":"1","owner":"bob"}`, `{"taskId":"1","status":"pending"}`, `{"taskId":"1","status":"bogus"}`} {
		tl.Apply(Event{Kind: "tool_start", ToolUseID: "u1", Name: "TaskUpdate", Input: json.RawMessage(input)}, 3)
		if it, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "u1", OK: true}, 4); ok {
			t.Fatalf("%s produced %+v", input, it)
		}
	}
}

func TestAFailedTaskUpdateLeavesTheTaskAsItWas(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "c1", Name: "TaskCreate", Input: json.RawMessage(`{"subject":"read"}`)}, 1)
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "c1", OK: true, Output: str("Task #1 created successfully: read")}, 2)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "u1", Name: "TaskUpdate", Input: json.RawMessage(`{"taskId":"1","status":"deleted"}`)}, 3)
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "u1", OK: false, Output: str("interrupted")}, 4); ok {
		t.Fatal("failed TaskUpdate produced an item")
	}
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "u2", Name: "TaskUpdate", Input: json.RawMessage(`{"taskId":"1","status":"completed"}`)}, 5)
	it, _ := tl.Apply(Event{Kind: "tool_end", ToolUseID: "u2", OK: true}, 6)
	if want := []proto.TaskItem{{ID: "1", Text: "read", Status: "completed"}}; !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("%+v", it.Tasks)
	}
}

func TestARestoredTimelineKeepsClaudesTasks(t *testing.T) {
	old := New()
	for n, subject := range []string{"read", "fix"} {
		id := strconv.Itoa(n + 1)
		old.Apply(Event{Kind: "tool_start", ToolUseID: "c" + id, Name: "TaskCreate", Input: json.RawMessage(`{"subject":"` + subject + `"}`)}, 1)
		old.Apply(Event{Kind: "tool_end", ToolUseID: "c" + id, OK: true, Output: str("Task #" + id + " created successfully: " + subject)}, 2)
	}
	old.Apply(Event{Kind: "tool_start", ToolUseID: "w1", Name: "TodoWrite", Input: json.RawMessage(`{"todos":[{"content":"other","status":"pending"}]}`)}, 2)
	page, _ := old.Page(0, 100)
	raw, _ := json.Marshal(page)
	var stored []proto.Item
	_ = json.Unmarshal(raw, &stored)

	tl := New()
	tl.Load(stored)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "u1", Name: "TaskUpdate", Input: json.RawMessage(`{"taskId":"1","status":"completed"}`)}, 3)
	it, _ := tl.Apply(Event{Kind: "tool_end", ToolUseID: "u1", OK: true}, 4)
	if want := []proto.TaskItem{{ID: "1", Text: "read", Status: "completed"}, {ID: "2", Text: "fix", Status: "pending"}}; !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("%+v", it.Tasks)
	}
}

func TestAFailedTaskCreateOrAnUpdateOfAnUnknownTaskAddsNoTask(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "c1", Name: "TaskCreate", Input: json.RawMessage(`{"subject":"read"}`)}, 1)
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "c1", OK: false, Output: str("Error: no task list")}, 2); ok {
		t.Fatal("failed TaskCreate produced an item")
	}
	it, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "u1", Name: "TaskUpdate", Input: json.RawMessage(`{"taskId":"7","status":"completed"}`)}, 3)
	if it.Kind != "tool" {
		t.Fatalf("update of an unknown task: %+v", it)
	}
}

func TestClearForgetsClaudesTasks(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "c1", Name: "TaskCreate", Input: json.RawMessage(`{"subject":"old"}`)}, 1)
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "c1", OK: true, Output: str("Task #1 created successfully: old")}, 2)
	tl.Clear()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "c2", Name: "TaskCreate", Input: json.RawMessage(`{"subject":"new"}`)}, 3)
	it, _ := tl.Apply(Event{Kind: "tool_end", ToolUseID: "c2", OK: true, Output: str("Task #1 created successfully: new")}, 4)
	if want := []proto.TaskItem{{ID: "1", Text: "new", Status: "pending"}}; !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("%+v", it.Tasks)
	}
}

func TestPrebuiltDetailWins(t *testing.T) {
	tl := New()
	d := proto.ToolDetail{Kind: "shell", Command: "go test"}
	it, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "c1", Name: "commandExecution", Detail: &d}, 1)
	if it.Call.Detail.Command != "go test" {
		t.Fatalf("%+v", it.Call.Detail)
	}
}

func TestStartEpochStopsMerging(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "assistant_text", Text: "a"}, 1)
	if tl.StartEpoch() != 1 {
		t.Fatal("epoch")
	}
	it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "b"}, 2)
	if it.Seq != 2 {
		t.Fatalf("merged across epochs: %+v", it)
	}
}

func TestClearDropsItemsButKeepsCounting(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash"}, 1)
	tl.Apply(Event{Kind: "assistant_text", Text: "a"}, 2)
	tl.Clear()
	if items, _ := tl.Page(0, 200); len(items) != 0 {
		t.Fatalf("items survived: %v", items)
	}
	if epoch, seq := tl.State(); epoch != 1 || seq != 2 {
		t.Fatalf("state: epoch %d seq %d", epoch, seq)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true}, 3); ok {
		t.Fatal("tool from the old conversation updated")
	}
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "b"}, 4); it.Seq != 3 || it.Text != "b" {
		t.Fatalf("after clear: %+v", it)
	}
}

func TestOutputIsClamped(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash"}, 1)
	it, _ := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true, Output: str(strings.Repeat("x", proto.ToolOutputLimit+10))}, 2)
	if !strings.HasSuffix(*it.Call.Output, "\n… truncated") {
		t.Fatal("not truncated")
	}
}

func TestPage(t *testing.T) {
	tl := New()
	for n := range 5 {
		tl.Apply(Event{Kind: "user", Text: string(rune('a' + n))}, int64(n))
	}
	items, older := tl.Page(0, 2)
	if len(items) != 2 || items[0].Seq != 4 || !older {
		t.Fatalf("tail page: %v %v", items, older)
	}
	items, older = tl.Page(3, 200)
	if len(items) != 2 || items[0].Seq != 4 || !older {
		t.Fatalf("since page: %v %v", items, older)
	}
	if _, max := tl.State(); max != 5 {
		t.Fatal("maxSeq")
	}
}

func TestPagingBackSaysExactlyWhetherOlderItemsRemain(t *testing.T) {
	tl := New()
	for n := range 5 {
		tl.Apply(Event{Kind: "user", Text: string(rune('a' + n))}, int64(n))
	}
	items, older := tl.Before(4, 2, false)
	if len(items) != 2 || items[0].Seq != 2 || items[1].Seq != 3 || !older {
		t.Fatalf("middle page: %v %v", items, older)
	}
	items, older = tl.Before(3, 2, false)
	if len(items) != 2 || items[0].Seq != 1 || older {
		t.Fatalf("last page: %v %v", items, older)
	}
	if items, older = tl.Before(1, 10, false); len(items) != 0 || older {
		t.Fatalf("before the first: %v %v", items, older)
	}
	if items, older = tl.Before(100, 10, false); len(items) != 5 || older {
		t.Fatalf("past the end: %v %v", items, older)
	}
}

func TestPagingBackSkipsSubagentItemsUnlessAsked(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "a"}, 1)
	tl.Apply(Event{Kind: "assistant_text", Text: "sub", ParentToolUseID: "t1"}, 2)
	tl.Apply(Event{Kind: "user", Text: "b"}, 3)
	if items, older := tl.Before(3, 1, false); len(items) != 1 || items[0].Text != "a" || older {
		t.Fatalf("own: %v %v", items, older)
	}
	if items, older := tl.Before(3, 1, true); len(items) != 1 || items[0].Text != "sub" || !older {
		t.Fatalf("with sub-agents: %v %v", items, older)
	}
}

func TestPageWithoutRoomReturnsNothing(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "a"}, 1)
	for _, limit := range []int{0, -1} {
		if items, older := tl.Page(0, limit); len(items) != 0 || !older {
			t.Fatalf("limit %d: %v %v", limit, items, older)
		}
	}
}

func TestTodoWriteToleratesOddEntries(t *testing.T) {
	tl := New()
	it, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "TodoWrite", Input: json.RawMessage(`{"todos":[{"content":1,"status":"completed"},"x",null]}`)}, 1)
	want := []proto.TaskItem{{Text: "", Status: "completed"}, {Text: "", Status: "pending"}, {Text: "", Status: "pending"}}
	if it.Kind != "tasks" || !reflect.DeepEqual(it.Tasks, want) {
		t.Fatalf("%+v", it)
	}
}

func TestContinueStartsANewEpochPastTheOldSeq(t *testing.T) {
	tl := New()
	tl.Continue(3, 12)
	if epoch, seq := tl.State(); epoch != 4 || seq != 12 {
		t.Fatalf("state = %d, %d", epoch, seq)
	}
	it, _ := tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	if it.Seq != 13 || it.ID != "i13" {
		t.Fatalf("first item after continue: %+v", it)
	}
}

func TestASubagentsItemsCarryTheirParentAndPageOnlyWithSubagents(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "assistant_text", Text: "a"}, 1)
	sub, _ := tl.Apply(Event{Kind: "assistant_text", Text: "b", ParentToolUseID: "t1"}, 2)
	if sub.Seq != 2 || sub.Text != "b" || sub.ParentToolUseID != "t1" {
		t.Fatalf("a sub-agent's text merged into the agent's: %+v", sub)
	}
	if items, _ := tl.Page(0, 10); len(items) != 1 || items[0].Text != "a" {
		t.Fatalf("Page: %+v", items)
	}
	if items, _ := tl.PageWithSubagents(0, 10); len(items) != 2 {
		t.Fatalf("PageWithSubagents: %+v", items)
	}
}

func TestASubagentsToolStillEndsAfterTheNextPrompt(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Read", Input: json.RawMessage(`{"file_path":"a.go"}`), ParentToolUseID: "t1"}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t3", Name: "Read", Input: json.RawMessage(`{"file_path":"b.go"}`)}, 1)
	tl.StartEpoch()
	if it, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t2", OK: true}, 2); !ok || it.Call.Status != "ok" {
		t.Fatalf("%+v", it)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t3", OK: true}, 2); ok {
		t.Fatal("the agent's own tool outlived its epoch")
	}
}

func TestABackgroundCommandEndsAfterTheNextPromptAndNamesWhatStopsIt(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"bun run dev","run_in_background":true}`)}, 1)
	if _, ok := tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"}, 2); ok {
		t.Fatal("going to the background changed what shows")
	}
	tl.StartEpoch()
	stop, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "TaskStop", Input: json.RawMessage(`{"task_id":"b1"}`)}, 3)
	if d := stop.Call.Detail; d.Kind != "shell" || d.Command != "bun run dev" {
		t.Fatalf("stop: %+v", d)
	}
	it, ok := tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true}, 9)
	if !ok || it.Call.Status != "ok" || *it.Call.DurationMs != 8 {
		t.Fatalf("end: %+v", it)
	}
	for _, c := range []struct{ name, input string }{{"TaskStop", `{"task_id":"b9"}`}, {"BashOutput", `{"bash_id":"b9"}`}} {
		other, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: c.name, Name: c.name, Input: json.RawMessage(c.input)}, 10)
		if other.Call.Detail.Kind != "other" {
			t.Fatalf("%s on an unknown task: %+v", c.name, other.Call.Detail)
		}
	}
}

func TestAStopOnABackgroundAgentNamesItsTask(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Agent", Input: json.RawMessage(`{"description":"Standards review","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "a1"}, 2)
	stop, _ := tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "TaskStop", Input: json.RawMessage(`{"task_id":"a1"}`)}, 3)
	want := proto.ToolDetail{Kind: "other", Name: "TaskStop", Input: json.RawMessage(`{"task_id":"a1"}`), Description: "Standards review"}
	if !reflect.DeepEqual(stop.Call.Detail, want) {
		t.Fatalf("stop: %+v", stop.Call.Detail)
	}
}

func TestOnlyAResumeSetsAnEndedBackgroundAgentRunningAgain(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Agent", Input: json.RawMessage(`{"description":"Review","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "a1"}, 2)
	out := "Done."
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true, Output: &out}, 3)
	tl.StartEpoch()
	waiting := "Still waiting on tests."
	if _, ok := tl.Apply(Event{Kind: "tool_background", TaskID: "a1", Output: &waiting}, 4); ok {
		t.Fatal("a stray notification set the agent running")
	}
	it, ok := tl.Apply(Event{Kind: "tool_resumed", TaskID: "a1"}, 5)
	if !ok || it.Call.Status != "running" || it.Call.DurationMs != nil || *it.Call.Output != "Done." || tl.BackgroundAgents() != 1 {
		t.Fatalf("resumed: %+v", it.Call)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_resumed", TaskID: "a1"}, 6); ok {
		t.Fatal("resuming a running agent changed it")
	}
}

func TestABackgroundCallTheAgentStoppedEndsAtTheStopsResult(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"npx wrangler login","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"}, 2)
	tl.StartEpoch()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "TaskStop", Input: json.RawMessage(`{"task_id":"b1"}`)}, 3)
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "t2", OK: true}, 4)
	it, ok := tl.Apply(Event{Kind: "tool_end", TaskID: "b1", OK: true}, 4)
	if !ok || it.Call.ToolUseID != "t1" || it.Call.Status != "ok" || *it.Call.DurationMs != 3 {
		t.Fatalf("stopped: %+v", it)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_end", TaskID: "b9", OK: true}, 5); ok {
		t.Fatal("an unknown task ended something")
	}
}

func TestAPromptIsUnansweredUntilTheAgentWritesAndASubAgentOrCompactionIsNoAnswer(t *testing.T) {
	tl := New()
	if tl.Unanswered() {
		t.Fatal("an empty timeline is unanswered")
	}
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "s1", Name: "Read", ParentToolUseID: "t1"}, 2)
	tl.Apply(Event{Kind: "compacted", Trigger: "auto"}, 3)
	if !tl.Unanswered() {
		t.Fatal("a sub-agent's tool or a compaction answered the prompt")
	}
	tl.Apply(Event{Kind: "assistant_text", Text: "Once"}, 4)
	if tl.Unanswered() {
		t.Fatal("a reply left the prompt unanswered")
	}
}

func TestASecondInterruptInARowEndsNothing(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	tl.Apply(Event{Kind: "result", Error: "interrupted"}, 2)
	if _, ok := tl.Apply(Event{Kind: "result", Error: "interrupted"}, 3); ok {
		t.Fatal("a turn ended twice")
	}
}

func TestATurnAnInterruptOrErrorEndedIsNotTimedAsDone(t *testing.T) {
	for _, end := range []Event{{Kind: "result", Error: "interrupted", DurationMs: 9000}, {Kind: "result", Error: "API Error: 500"}} {
		tl := New()
		tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
		tl.Apply(end, 2)
		if _, ok := tl.Apply(Event{Kind: "result", OK: true, DurationMs: 963584}, 3); ok {
			t.Errorf("%s: Claude's turn_duration ended the turn again", end.Error)
		}
		if items, _ := tl.Page(0, 10); len(items) != 2 || items[1].OK || items[1].DurationMs != end.DurationMs {
			t.Errorf("%s: got %+v", end.Error, items)
		}
	}
}

func TestAnInterruptAfterClaudeTimedTheTurnEndsItInterrupted(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	done, _ := tl.Apply(Event{Kind: "result", OK: true, DurationMs: 5000}, 2)
	end, ok := tl.Apply(Event{Kind: "result", Error: "interrupted"}, 3)
	if !ok || end.ID != done.ID || end.OK || end.Error != "interrupted" || end.DurationMs != 5000 {
		t.Fatalf("got %+v from %+v", end, done)
	}
	if items, _ := tl.Page(0, 10); len(items) != 2 {
		t.Fatalf("got %+v", items)
	}
}

func TestAnErrorAfterADoneTurnEndsATurnOfItsOwn(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	tl.Apply(Event{Kind: "result", OK: true}, 2)
	tl.Apply(Event{Kind: "result", Error: "You've hit your session limit"}, 3)
	tl.Apply(Event{Kind: "result", OK: true}, 4)
	if items, _ := tl.Page(0, 10); len(items) != 3 || !items[1].OK || items[2].OK {
		t.Fatalf("got %+v", items)
	}
}

func TestAnErrorClaudeRetriedBecomesANoticeInTheTurnItLeftGoing(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	failed, _ := tl.Apply(Event{Kind: "result", Error: "API Error: Your computer went to sleep mid-response."}, 2)
	notice, ok := tl.Apply(Event{Kind: "retried"}, 3)
	if !ok || notice.ID != failed.ID || notice.Kind != "notice" || notice.Error != failed.Error {
		t.Fatalf("got %+v from %+v", notice, failed)
	}
	tl.Apply(Event{Kind: "assistant_text", Text: "Picking up where I left off."}, 4)
	tl.Apply(Event{Kind: "result", OK: true, DurationMs: 9000}, 5)
	if items, _ := tl.Page(0, 10); len(items) != 4 || items[3].Kind != "result" || !items[3].OK {
		t.Fatalf("got %+v", items)
	}
}

func TestAnErrorClaudeRetriedBecomesANoticeThoughItsStreamDraftedTheRetryFirst(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	failed, _ := tl.Apply(Event{Kind: "result", Error: "API Error: Your computer went to sleep mid-response."}, 2)
	draft, _ := tl.Apply(Event{Kind: "assistant_draft", Text: "Picking", Draft: "2:0"}, 3)
	if notice, ok := tl.Apply(Event{Kind: "retried"}, 4); !ok || notice.ID != failed.ID || notice.Kind != "notice" {
		t.Fatalf("got %+v from %+v", notice, failed)
	}
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "Picking up where I left off."}, 4); it.ID != draft.ID {
		t.Fatalf("the retry's text left its draft: %+v", it)
	}
	tl.Apply(Event{Kind: "result", OK: true, DurationMs: 9000}, 5)
	items, _ := tl.Page(0, 10)
	if len(items) != 4 || items[1].Kind != "notice" || items[2].Text != "Picking up where I left off." || !items[3].OK {
		t.Fatalf("got %+v", items)
	}
}

func TestOnlyATurnAnErrorEndedIsRetried(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	if _, ok := tl.Apply(Event{Kind: "retried"}, 2); ok {
		t.Fatal("retried a prompt")
	}
	tl.Apply(Event{Kind: "result", Error: "interrupted"}, 3)
	if _, ok := tl.Apply(Event{Kind: "retried"}, 4); ok {
		t.Fatal("retried an interrupt")
	}
}

func TestANoticeSaysWhyTheAgentWentOn(t *testing.T) {
	tl := New()
	it, ok := tl.Apply(Event{Kind: "notice", Text: "Stop hook: tests fail"}, 1)
	if !ok || it.Kind != "notice" || it.Text != "Stop hook: tests fail" {
		t.Fatalf("got %+v", it)
	}
}

func TestPastedImagesJoinTheNewestPrompt(t *testing.T) {
	const images = "# Attached images\n\n- /tmp/1.png"
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "brief", ParentToolUseID: "t1"}, 1)
	if _, ok := tl.Apply(Event{Kind: "user_images", Text: images}, 1); ok {
		t.Fatal("images joined no prompt, or a sub-agent's")
	}
	for prompt, want := range map[string]string{"look": "look\n\n" + images, "": images} {
		sent, _ := tl.Apply(Event{Kind: "user", Text: prompt}, 2)
		got, ok := tl.Apply(Event{Kind: "user_images", Text: images}, 3)
		if !ok || got.ID != sent.ID || got.Text != want {
			t.Errorf("%q: got %+v", prompt, got)
		}
	}
}

func TestPastedImagesJoinOnlyThePromptTheyFollow(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "fix the screenshots"}, 1)
	tl.Apply(Event{Kind: "assistant_text", Text: "done"}, 2)
	tl.Apply(Event{Kind: "result", OK: true}, 3)
	// An image-only prompt, or a slash command typed with an image, writes no prompt of its own.
	if got, ok := tl.Apply(Event{Kind: "user_images", Text: "# Attached images\n\n- /tmp/6.webp"}, 4); ok {
		t.Fatalf("images joined an earlier turn's prompt: %+v", got)
	}
	if items, _ := tl.Page(0, 10); items[0].Text != "fix the screenshots" {
		t.Fatalf("got %+v", items[0])
	}
}

func TestADraftGrowsUntilTheTranscriptWritesItsBlock(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	think, _ := tl.Apply(Event{Kind: "thinking_draft", Text: "Let", Draft: "1:0"}, 2)
	tl.Apply(Event{Kind: "thinking_draft", Text: " me see", Draft: "1:0"}, 2)
	first, _ := tl.Apply(Event{Kind: "assistant_draft", Text: "Hel", Draft: "1:1"}, 3)
	grown, _ := tl.Apply(Event{Kind: "assistant_draft", Text: "lo", Draft: "1:1"}, 3)
	if grown.ID != first.ID || grown.Text != "Hello" {
		t.Fatalf("grown: %+v", grown)
	}
	second, _ := tl.Apply(Event{Kind: "assistant_draft", Text: "And", Draft: "2:0"}, 4)
	if second.ID == first.ID {
		t.Fatal("a new block merged into the last")
	}
	if it, _ := tl.Apply(Event{Kind: "thinking", Text: "Let me see."}, 5); it.ID != think.ID || it.Text != "Let me see." {
		t.Fatalf("thinking: %+v", it)
	}
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "Hello!"}, 5); it.ID != first.ID || it.Text != "Hello!" {
		t.Fatalf("first: %+v", it)
	}
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "And done."}, 6); it.ID != second.ID || it.Text != "And done." {
		t.Fatalf("second: %+v", it)
	}
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "More"}, 7); it.ID == second.ID {
		t.Fatal("text after the drafts merged into a written one")
	}
	if items, _ := tl.Page(0, 10); len(items) != 5 {
		t.Fatalf("%d items", len(items))
	}
}

func TestATurnsEndLeavesADraftTheTranscriptNeverWrote(t *testing.T) {
	tl := New()
	draft, _ := tl.Apply(Event{Kind: "assistant_draft", Text: "Half", Draft: "1:0"}, 1)
	tl.Apply(Event{Kind: "result", OK: true}, 2)
	if it, _ := tl.Apply(Event{Kind: "assistant_text", Text: "Next turn"}, 3); it.ID == draft.ID {
		t.Fatal("the next turn's text replaced the old draft")
	}
}

func TestASubagentsModelShowsOnItsCall(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Agent", Input: json.RawMessage(`{"description":"Look","model":"haiku"}`)}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Bash", Input: json.RawMessage(`{"command":"ls"}`)}, 1)
	before, _ := tl.Page(0, 10)
	if before[0].Call.Detail.Model != "haiku" {
		t.Fatalf("from input: %+v", before[0].Call.Detail)
	}
	tl.StartEpoch()
	it, ok := tl.Apply(Event{Kind: "tool_model", ToolUseID: "t1", Name: "claude-haiku-4-5"}, 2)
	if !ok || it.Call.Detail.Model != "claude-haiku-4-5" || before[0].Call.Detail.Model != "haiku" {
		t.Fatalf("%+v", it)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_model", ToolUseID: "t1", Name: "claude-haiku-4-5"}, 3); ok {
		t.Fatal("the same model changed what shows")
	}
	if _, ok := tl.Apply(Event{Kind: "tool_model", ToolUseID: "t2", Name: "claude-haiku-4-5"}, 3); ok {
		t.Fatal("a command got a model")
	}
}

func TestASubagentsContextShowsOnItsCall(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Agent", Input: json.RawMessage(`{"description":"Look"}`)}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Bash", Input: json.RawMessage(`{"command":"ls"}`)}, 1)
	it, ok := tl.Apply(Event{Kind: "tool_tokens", ToolUseID: "t1", Tokens: 32900}, 2)
	if !ok || it.Call.Detail.Tokens != 32900 {
		t.Fatalf("%+v", it)
	}
	if _, ok := tl.Apply(Event{Kind: "tool_tokens", ToolUseID: "t1", Tokens: 32900}, 3); ok {
		t.Fatal("the same count changed what shows")
	}
	if _, ok := tl.Apply(Event{Kind: "tool_tokens", ToolUseID: "t2", Tokens: 10}, 3); ok {
		t.Fatal("a command got a count")
	}
}

func TestLastingNamesTheBackgroundCallsAndCountsItsAgents(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"bun run dev","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Agent", Input: json.RawMessage(`{"description":"Look","run_in_background":true}`)}, 2)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t2", TaskID: "a2"}, 2)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t3", Name: "Workflow", Input: json.RawMessage(`{"script":"export const meta = {}"}`)}, 2)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t3", TaskID: "wf3"}, 2)
	tl.StartEpoch()
	if got := tl.Lasting(); !reflect.DeepEqual(got, []string{"t1", "t2", "t3"}) || tl.BackgroundAgents() != 2 {
		t.Fatalf("%v, %d agents", got, tl.BackgroundAgents())
	}
	tl.Apply(Event{Kind: "tool_end", TaskID: "a2", OK: true}, 3)
	tl.Apply(Event{Kind: "tool_end", TaskID: "wf3", OK: true}, 3)
	if got := tl.Lasting(); !reflect.DeepEqual(got, []string{"t1"}) || tl.BackgroundAgents() != 0 {
		t.Fatalf("%v, %d agents", got, tl.BackgroundAgents())
	}
}

func TestLastingAgentsNamesTheTasksOfBackgroundSubagentsAndWorkflowsOnly(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"bun run dev","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Agent", Input: json.RawMessage(`{"description":"Look","run_in_background":true}`)}, 2)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t2", TaskID: "a2"}, 2)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t3", Name: "Workflow", Input: json.RawMessage(`{"script":"export const meta = {}"}`)}, 2)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t3", TaskID: "w3", Run: "r3"}, 2)
	if got := tl.LastingAgents(); !reflect.DeepEqual(got, []string{"a2", "w3"}) {
		t.Fatalf("%v", got)
	}
	tl.Apply(Event{Kind: "tool_end", TaskID: "a2", OK: true}, 3)
	tl.Apply(Event{Kind: "tool_end", TaskID: "w3", OK: true}, 3)
	if got := tl.LastingAgents(); len(got) != 0 {
		t.Fatalf("%v", got)
	}
}

func TestOnlyACallStillRunningInTheBackgroundIsInBackground(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Bash", Input: json.RawMessage(`{"command":"bun run dev","run_in_background":true}`)}, 1)
	tl.Apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Bash", Input: json.RawMessage(`{"command":"ls"}`)}, 1)
	tl.Apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "b1"}, 2)
	for id, want := range map[string]bool{"b1": true, "t1": true, "t2": false, "bogus": false} {
		if got := tl.InBackground(id); got != want {
			t.Errorf("InBackground(%s) = %v", id, got)
		}
	}
	tl.Apply(Event{Kind: "tool_end", ToolUseID: "t1", OK: true}, 9)
	if tl.InBackground("b1") {
		t.Fatal("an ended call is still in the background")
	}
}

func TestATimelineLoadedAfterAnUpgradeEndsTheBackgroundAgentItCarriedWhenItsTaskEnds(t *testing.T) {
	before := New()
	var order []string
	stored := map[string]proto.Item{}
	apply := func(e Event, ts int64) {
		it, ok := before.Apply(e, ts)
		if !ok || strings.HasSuffix(e.Kind, "_draft") {
			return
		}
		if _, seen := stored[it.ID]; !seen {
			order = append(order, it.ID)
		}
		stored[it.ID] = it
	}
	agent := json.RawMessage(`{"description":"Look","run_in_background":true}`)
	apply(Event{Kind: "user", Text: "look around"}, 1)
	apply(Event{Kind: "thinking_draft", Text: "Where first", Draft: "1:0"}, 1)
	apply(Event{Kind: "tool_start", ToolUseID: "t1", Name: "Agent", Input: agent}, 2)
	apply(Event{Kind: "tool_background", ToolUseID: "t1", TaskID: "a1"}, 2)
	apply(Event{Kind: "tool_start", ToolUseID: "t2", Name: "Agent", Input: agent}, 3)
	apply(Event{Kind: "tool_background", ToolUseID: "t2", TaskID: "a2", Detached: true}, 3)
	apply(Event{Kind: "result", OK: true}, 4)

	var items []proto.Item
	for _, id := range order {
		raw, _ := json.Marshal(stored[id])
		var it proto.Item
		if err := json.Unmarshal(raw, &it); err != nil {
			t.Fatal(err)
		}
		items = append(items, it)
	}
	raw, _ := json.Marshal(before.Background())
	var carried Background
	if err := json.Unmarshal(raw, &carried); err != nil {
		t.Fatal(err)
	}
	if carried.Tasks == nil {
		carried.Tasks = map[string]string{}
	}
	carried.Tasks["gone"], carried.Lasting = "t9", append(carried.Lasting, "t9")

	after := New()
	after.Load(items)
	after.Adopt(carried)
	after.StartEpoch()
	if got := after.LastingAgents(); !reflect.DeepEqual(got, []string{"a1", "a2"}) || after.BackgroundAgents() != 1 {
		t.Fatalf("%v, %d agents", got, after.BackgroundAgents())
	}
	it, ok := after.Apply(Event{Kind: "tool_end", TaskID: "a1", OK: true, Output: str("Found it.")}, 9)
	if !ok || it.Call.ToolUseID != "t1" || it.Call.Status != "ok" || after.BackgroundAgents() != 0 {
		t.Fatalf("ended: %+v, %d agents", it.Call, after.BackgroundAgents())
	}
}

func TestUnseenDropsTextAStoredTimelineSplitAroundAnotherSubAgentsItem(t *testing.T) {
	shown := []proto.Item{{Kind: "assistant", Text: "one", ParentToolUseID: "t1"}, {Kind: "assistant", Text: "two", ParentToolUseID: "t1"}}
	unseen := Unseen(shown)
	for _, text := range []string{"one", "two"} {
		if got := unseen([]Event{{Kind: "assistant_text", Text: text, ParentToolUseID: "t1"}}); len(got) != 0 {
			t.Fatalf("%q came again: %+v", text, got)
		}
	}
	if got := unseen([]Event{{Kind: "assistant_text", Text: "three", ParentToolUseID: "t1"}}); len(got) != 1 || got[0].Text != "three" {
		t.Fatalf("what came after: %+v", got)
	}
}

func TestAMessagePocketdSendsShowsWithItsOriginAndTheUsersOwnWithNone(t *testing.T) {
	tl := New()
	tl.Expect("Delegated task t1 reached a terminal state.\n", "wake")
	own, _ := tl.Apply(Event{Kind: "user", Text: "hi"}, 1)
	wake, _ := tl.Apply(Event{Kind: "user", Text: "Delegated task t1 reached a terminal state."}, 2)
	again, _ := tl.Apply(Event{Kind: "user", Text: "Delegated task t1 reached a terminal state."}, 3)
	tl.Expect("never sent", "wake")
	tl.Expect("never sent", "")
	unsent, _ := tl.Apply(Event{Kind: "user", Text: "never sent"}, 4)
	if got := []string{own.Origin, wake.Origin, again.Origin, unsent.Origin}; !slices.Equal(got, []string{"", "wake", "", ""}) {
		t.Fatalf("origins = %q", got)
	}
}

func TestAHandOffsTurnShowsWithTheBotThatSentIt(t *testing.T) {
	tl := New()
	tl.ExpectFrom("Hand-off from PM: test the login form", "handoff", "PM", &proto.Via{Kind: proto.ViaHandoff, From: "bot_pm", Brief: "test the login form"})
	item, _ := tl.Apply(Event{Kind: "user", Text: "Hand-off from PM: test the login form"}, 1)
	if item.Origin != "handoff" || item.From != "PM" || item.Via == nil || item.Via.From != "bot_pm" {
		t.Fatalf("hand-off item = %+v", item)
	}
	b, _ := json.Marshal(item)
	if !strings.Contains(string(b), `"origin":"handoff","from":"PM"`) {
		t.Fatalf("wire = %s", b)
	}
	var back proto.Item
	if err := json.Unmarshal(b, &back); err != nil || back.From != "PM" {
		t.Fatalf("read back = %+v, %v", back, err)
	}
}

func TestTwoIdenticalMessagesPocketdSendsBothShowWithTheirOrigin(t *testing.T) {
	tl := New()
	wake := "Delegated task t1 reached a terminal state."
	tl.Expect(wake, "wake")
	tl.Expect(wake, "wake")
	tl.Expect(wake, "wake")
	tl.Expect(wake, "")
	first, _ := tl.Apply(Event{Kind: "user", Text: wake}, 1)
	second, _ := tl.Apply(Event{Kind: "user", Text: wake}, 2)
	typed, _ := tl.Apply(Event{Kind: "user", Text: wake}, 3)
	if got := []string{first.Origin, second.Origin, typed.Origin}; !slices.Equal(got, []string{"wake", "wake", ""}) {
		t.Fatalf("origins = %q", got)
	}
}

func TestUnseenDropsANoteAStoredTimelineKeptAsThinking(t *testing.T) {
	shown := []proto.Item{{Kind: "thinking", Text: "Reading the parser.", ParentToolUseID: "t1"}, {Kind: "tool", ParentToolUseID: "t1", Call: &proto.ToolCall{ToolUseID: "c1", Status: "ok"}}}
	unseen := Unseen(shown)
	if got := unseen([]Event{{Kind: "assistant_text", Text: "Reading the parser.", ParentToolUseID: "t1"}}); len(got) != 0 {
		t.Fatalf("the note came again: %+v", got)
	}
	if got := unseen([]Event{{Kind: "tool_start", ToolUseID: "c1", Name: "Bash", ParentToolUseID: "t1"}, {Kind: "tool_end", ToolUseID: "c1", OK: true, ParentToolUseID: "t1"}}); len(got) != 0 {
		t.Fatalf("the call came again: %+v", got)
	}
}

// A new bot's kickoff turn shows as the "Bot created" notice, never as the owner's message, and the owner's own
// message after it shows as theirs.
func TestABotsKickoffTurnShowsAsTheCreatedNotice(t *testing.T) {
	tl := New()
	tl.Expect(proto.BotKickoff, "")
	kick, _ := tl.Apply(Event{Kind: "user", Text: proto.BotKickoff + "\n"}, 1)
	if want := (proto.Item{ID: kick.ID, Seq: kick.Seq, Ts: 1, Kind: "notice", Text: "Bot created", Created: true}); !reflect.DeepEqual(kick, want) {
		t.Fatalf("kickoff = %+v", kick)
	}
	if mine, _ := tl.Apply(Event{Kind: "user", Text: "Watch example.com"}, 2); mine.Kind != "user" || mine.Created {
		t.Fatalf("the owner's message = %+v", mine)
	}
}

func TestACutDropsTheItemsFromItsSeqOnAndKeepsCounting(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "one"}, 1)
	tl.Apply(Event{Kind: "assistant_text", Text: "a"}, 2)
	tl.Apply(Event{Kind: "user", Text: "two"}, 3)
	tl.Apply(Event{Kind: "assistant_text", Text: "b"}, 4)
	epoch, _ := tl.State()
	tl.Cut(3)
	if _, ok := tl.Item(3); ok {
		t.Fatal("the cut item stayed")
	}
	if it, ok := tl.Item(2); !ok || it.Text != "a" {
		t.Fatalf("the kept item went: %+v", it)
	}
	if e, _ := tl.State(); e != epoch+1 {
		t.Fatalf("epoch %d, want %d", e, epoch+1)
	}
	if it, _ := tl.Apply(Event{Kind: "user", Text: "three"}, 5); it.Seq != 5 {
		t.Fatalf("a new item took seq %d", it.Seq)
	}
}

func TestAStopWhosePromptNeverShowedIsNotPinnedOnTheNextTurnsFailure(t *testing.T) {
	tl := New()
	tl.StoppedBy(proto.StoppedByOwner, true)
	tl.Apply(Event{Kind: "user", Text: "next"}, 1)
	if it, _ := tl.Apply(Event{Kind: "result", Error: "overloaded"}, 2); it.Stopped != nil {
		t.Fatalf("stopped %+v", it.Stopped)
	}
}

func TestAStopBetweenATurnsStartAndItsPromptShowingStillSaysWho(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "first"}, 1)
	tl.Apply(Event{Kind: "result", OK: true}, 2)
	tl.StoppedBy(proto.StoppedByOwner, false)
	tl.Apply(Event{Kind: "user", Text: "second"}, 3)
	if it, _ := tl.Apply(Event{Kind: "result", Error: "interrupted"}, 4); it.Stopped == nil || it.Stopped.By != proto.StoppedByOwner {
		t.Fatalf("stopped %+v", it.Stopped)
	}
}

func TestAnAskKeepsItsPlaceAndTakesItsAnswer(t *testing.T) {
	tl := New()
	ask := func(a proto.Ask) (proto.Item, bool) { return tl.Apply(Event{Kind: "ask", Ask: &a}, 1) }
	first, _ := ask(proto.Ask{RequestID: "r1", ToolName: "Bash", Of: &proto.AskPlace{N: 1, Total: 2}})
	ask(proto.Ask{RequestID: "r2", ToolName: "Bash"})
	if _, changed := ask(proto.Ask{RequestID: "r1", ToolName: "Bash", Of: &proto.AskPlace{N: 1, Total: 2}}); changed {
		t.Error("the same ask changed its item")
	}
	it, changed := ask(proto.Ask{RequestID: "r1", ToolName: "Bash", Answer: proto.AnswerOnce})
	if items, _ := tl.Page(0, 9); !changed || it.ID != first.ID || len(items) != 2 || items[0].Ask.Answer != proto.AnswerOnce || items[1].Ask.Answer != "" {
		t.Fatalf("%v %+v", changed, items)
	}
}

func TestAHandOffEndsOnceAndReportsOnce(t *testing.T) {
	tl := New()
	handoff := func(task, state string) bool {
		_, changed := tl.Apply(Event{Kind: "handoff", Handoff: &proto.Handoff{TaskID: task, To: "bot_qa", State: state}}, 1)
		return changed
	}
	report := func() bool {
		_, changed := tl.Apply(Event{Kind: "report", Text: "Works", Via: &proto.Via{Kind: proto.ViaReport, From: "bot_qa", TaskID: "t1"}}, 1)
		return changed
	}
	for _, c := range []struct {
		name          string
		changed, want bool
	}{
		{"starts", handoff("t1", proto.HandoffWorking), true},
		{"still works", handoff("t1", proto.HandoffWorking), false},
		{"is done", handoff("t1", proto.HandoffDone), true},
		{"a late word that it works", handoff("t1", proto.HandoffWorking), false},
		{"reports", report(), true},
		{"reports again", report(), false},
		{"another, over before it showed", handoff("t2", proto.HandoffDone), false},
	} {
		if c.changed != c.want {
			t.Errorf("%s: changed %v", c.name, c.changed)
		}
	}
	if items, _ := tl.Page(0, 9); len(items) != 2 || items[0].Handoff.State != proto.HandoffDone || items[1].Text != "Works" {
		t.Fatalf("%+v", items)
	}
}

func TestRenderedPageUsesOnlyTheResultEvenInOlderTranscripts(t *testing.T) {
	call := &proto.ToolCall{
		Status: "ok",
		Detail: proto.ToolDetail{Kind: "other", Name: "mcp__anywhere__html_render", Input: json.RawMessage(`{"path":"/tmp/input.html"}`)},
		Output: str(`{"path":"/tmp/shown.html"}`),
	}
	items := []proto.Item{{Kind: "tool", Call: call}}
	if !RenderedPage(items, "/tmp/shown.html") || RenderedPage(items, "/tmp/input.html") {
		t.Fatal("expected only the returned path to be readable")
	}
	call.Name = "other.html_render"
	if RenderedPage(items, "/tmp/shown.html") {
		t.Fatal("detail must not override the actual tool name")
	}
	call.Name, call.Output = "anywhere.html_render", str(`{"path":"/tmp/shown.html"`)
	if RenderedPage(items, "/tmp/shown.html") {
		t.Fatal("accepted a malformed result")
	}
}

func TestRenderedCallFindsThePageOfThatCallOnly(t *testing.T) {
	ok := func(id, out string) proto.Item {
		return proto.Item{Kind: "tool", Call: &proto.ToolCall{ToolUseID: id, Name: "mcp__zoes__html_render", Status: "ok", Output: str(out)}}
	}
	items := []proto.Item{
		ok("call_1", `{"path":"/tmp/a.html","title":"A"}`),
		{Kind: "tool", Call: &proto.ToolCall{ToolUseID: "call_2", Name: "mcp__zoes__html_render", Status: "error", Output: str(`{"path":"/tmp/b.html","title":"B"}`)}},
		{Kind: "tool", Call: &proto.ToolCall{ToolUseID: "call_3", Name: "Bash", Status: "ok", Output: str(`{"path":"/tmp/c.html","title":"C"}`)}},
		ok("call_4", `{"path":"","title":"D"}`),
	}
	if path, title, found := RenderedCall(items, "call_1"); !found || path != "/tmp/a.html" || title != "A" {
		t.Fatalf("call_1: %q %q %v", path, title, found)
	}
	for _, id := range []string{"call_2", "call_3", "call_4", "call_9", ""} {
		if _, _, found := RenderedCall(items, id); found {
			t.Fatalf("%s resolved to a page", id)
		}
	}
}

func TestAPageIsOfferedOnlyByALinkOrCodeSpanInTheAgentsReply(t *testing.T) {
	const page = "/home/me/Downloads/my page(1).html"
	for _, c := range []struct {
		name, kind, text string
		want             bool
	}{
		{"a link", "assistant", "**[Open it](/home/me/Downloads/my%20page(1).html)**", true},
		{"a link in angle brackets", "assistant", "[Open it](</home/me/Downloads/my page(1).html>)", true},
		{"a file URL", "assistant", "[Open it](file:///home/me/Downloads/my%20page(1).html)", true},
		{"a link to a heading", "assistant", "[Open it](/home/me/Downloads/my%20page(1).html#plans)", true},
		{"a titled link", "assistant", `[Open it](/home/me/Downloads/my%20page(1).html "The page")`, true},
		{"brackets in the text", "assistant", "[Open [v2]](/home/me/Downloads/my%20page(1).html)", true},
		{"a linked picture", "assistant", "[![shot](/tmp/a.png)](/home/me/Downloads/my%20page(1).html)", true},
		{"after another link", "assistant", "See [notes](/tmp/a.md), then [it](/home/me/Downloads/my%20page(1).html).", true},
		{"a code span", "assistant", "Saved to `/home/me/Downloads/my page(1).html`.", true},
		{"a file URL in capitals", "assistant", "[Open it](FILE:///home/me/Downloads/my%20page(1).html)", true},
		{"escaped parentheses", "assistant", `[Open it](/home/me/Downloads/my%20page\(1\).html)`, true},
		{"a link to a line", "assistant", "[Open it](/home/me/Downloads/my%20page(1).html:12:3)", true},
		{"after a fenced block", "assistant", "```sh\nls\n```\n[Open it](/home/me/Downloads/my%20page(1).html)", true},
		{"after a fence in a list", "assistant", "- ~~~~\n  ~~~\n  ~~~~\n- [Open it](/home/me/Downloads/my%20page(1).html)", true},
		{"a fenced example", "assistant", "```md\n[Open it](/home/me/Downloads/my%20page(1).html)\n```", false},
		{"a quoted fenced example", "assistant", "> ~~~\n> `/home/me/Downloads/my page(1).html`\n> ~~~", false},
		{"a fence holding a shorter one", "assistant", "````\n```\n[Open it](/home/me/Downloads/my%20page(1).html)\n````", false},
		{"a fence still open", "assistant", "```\n[Open it](/home/me/Downloads/my%20page(1).html)", false},
		{"a link in a code span", "assistant", "`[Open it](/home/me/Downloads/my%20page(1).html)`", false},
		{"a character reference", "assistant", "[Open it](/home/me/Downloads/my%20page&#40;1&#41;.html)", true},
		{"a file URL in angle brackets", "assistant", "<file:///home/me/Downloads/my%20page(1).html>", true},
		{"a reference link", "assistant", "[Open it][page]\n\n[page]: /home/me/Downloads/my%20page(1).html", true},
		{"a link in a table", "assistant", "| Page |\n|---|\n| [Open it](/home/me/Downloads/my%20page(1).html) |", true},
		{"a link in a nested list", "assistant", "- Pages\n    - [Open it](/home/me/Downloads/my%20page(1).html)", true},
		{"after a quote that left a fence open", "assistant", "> ```md\n> example\n\n[Open it](/home/me/Downloads/my%20page(1).html)", true},
		{"a quoted marker in a fence", "assistant", "```md\n> ```\n[Open it](/home/me/Downloads/my%20page(1).html)\n```", false},
		{"an indented example", "assistant", "Like this:\n\n    [Open it](/home/me/Downloads/my%20page(1).html)", false},
		{"a link in a longer code span", "assistant", "``x `[Open it](/home/me/Downloads/my%20page(1).html)``", false},
		{"an HTML comment", "assistant", "<!-- [Open it](/home/me/Downloads/my%20page(1).html) -->", false},
		{"an image", "assistant", "![Open it](/home/me/Downloads/my%20page(1).html)", false},
		{"plain text", "assistant", "Saved to /home/me/Downloads/my page(1).html", false},
		{"a link to its folder", "assistant", "[Open it](/home/me/Downloads/)", false},
		{"a link to a longer path", "assistant", "[Open it](/mnt/home/me/Downloads/my%20page(1).html)", false},
		{"the user's link", "user", "[Open it](/home/me/Downloads/my%20page(1).html)", false},
	} {
		if got := LinksPage([]proto.Item{{Kind: c.kind, Text: c.text}}, page); got != c.want {
			t.Errorf("%s: %v", c.name, got)
		}
	}
}
