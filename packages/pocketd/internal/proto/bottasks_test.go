package proto

import "testing"

// Every bot.tasks.v1 verb has a hand-written golden, which the TS schema and the Swift kit decode too.
func TestEveryTaskVerbHasAGolden(t *testing.T) {
	seen := map[string]bool{}
	for _, name := range []string{"bot_tasks_list", "bot_tasks_list_count", "bot_task_detail", "bot_task_activity", "bot_task_comments", "bot_task_comment"} {
		m, err := DecodeClient(golden(t, "client", name+".json"))
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		seen[m.Type] = true
	}
	for _, verb := range TaskVerbs() {
		if !seen[verb] {
			t.Errorf("%s has no golden", verb)
		}
	}
}

func TestATaskListReadsItsFilterPageAndCountOnly(t *testing.T) {
	m, err := DecodeClient(golden(t, "client", "bot_tasks_list.json"))
	if err != nil || m.BotID != "bot-1" || m.TaskGroup != TaskNeeds || m.TaskCursor != "c1" || m.PageLimit != 50 || m.CountOnly {
		t.Fatalf("bot.tasks.list = %+v, %v", m, err)
	}
	m, err = DecodeClient(golden(t, "client", "bot_tasks_list_count.json"))
	if err != nil || !m.CountOnly || m.TaskGroup != "" || m.PageLimit != 0 {
		t.Fatalf("count-only bot.tasks.list = %+v, %v", m, err)
	}
}

func TestATaskCommentCarriesItsIDAndText(t *testing.T) {
	m, err := DecodeClient(golden(t, "client", "bot_task_comment.json"))
	if err != nil || m.TaskID != "task1" || m.CommentID != "cm-1" || m.Text != "Keep the old endpoint working too." {
		t.Fatalf("bot.task.comment = %+v, %v", m, err)
	}
}

func TestATaskVerbWithoutItsPartsIsMalformed(t *testing.T) {
	long := make([]byte, MaxTaskComment+1)
	for i := range long {
		long[i] = 'a'
	}
	for _, raw := range []string{
		`{"type":"bot.tasks.list","id":"1"}`,
		`{"type":"bot.tasks.list","id":"1","botId":"b","group":"later"}`,
		`{"type":"bot.tasks.list","id":"1","botId":"b","limit":0}`,
		`{"type":"bot.tasks.list","id":"1","botId":"b","limit":101}`,
		`{"type":"bot.task.detail","id":"1","botId":"b"}`,
		`{"type":"bot.task.activity","id":"1","botId":"b","taskId":"t","limit":1.5}`,
		`{"type":"bot.task.comments","id":"1","botId":"b","taskId":"t","cursor":3}`,
		`{"type":"bot.task.comment","id":"1","botId":"b","taskId":"t","commentId":"c","text":"  "}`,
		`{"type":"bot.task.comment","id":"1","botId":"b","taskId":"t","commentId":"c/1","text":"hi"}`,
		`{"type":"bot.task.comment","id":"1","botId":"b","taskId":"t","text":"hi"}`,
		`{"type":"bot.task.comment","id":"1","botId":"b","taskId":"t","commentId":"c","text":"` + string(long) + `"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Errorf("%s decoded", raw)
		}
	}
}
