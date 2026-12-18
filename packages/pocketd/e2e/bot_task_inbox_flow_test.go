//go:build unix

package e2e

import (
	"cmp"
	"encoding/json"
	"fmt"
	"maps"
	"slices"
	"strings"
	"sync/atomic"
	"testing"

	"pocketd/internal/proto"
)

// inboxSeq keeps polled requests' ids apart, so a late reply never answers a later request.
var inboxSeq atomic.Int64

func inboxAsk[T any](p *Phone, msg map[string]any) T {
	p.t.Helper()
	return answerTo[T](p, fmt.Sprintf("inbox-%d", inboxSeq.Add(1)), msg)
}

func inboxListFor(p *Phone, bot string, fields map[string]any) proto.BotTasks {
	p.t.Helper()
	msg := map[string]any{"type": "bot.tasks.list", "botId": bot}
	maps.Copy(msg, fields)
	return inboxAsk[proto.BotTasks](p, msg)
}

func inboxRequest[T any](p *Phone, typ, bot, task string, fields map[string]any) T {
	p.t.Helper()
	msg := map[string]any{"type": typ, "botId": bot, "taskId": task}
	maps.Copy(msg, fields)
	return inboxAsk[T](p, msg)
}

func inboxRowOf(l proto.BotTasks, task string) (proto.TaskRow, bool) {
	i := slices.IndexFunc(l.Rows, func(r proto.TaskRow) bool { return r.TaskID == task })
	if i < 0 {
		return proto.TaskRow{}, false
	}
	return l.Rows[i], true
}

func eventKinds(events []proto.TaskEvent) []string {
	var kinds []string
	for _, e := range events {
		kinds = append(kinds, e.Kind)
	}
	return kinds
}

func newestFirst(events []proto.TaskEvent) bool {
	return slices.IsSortedFunc(events, func(a, b proto.TaskEvent) int { return cmp.Compare(b.Time, a.Time) })
}

func TestTheOwnerWorksATaskFromTheBotsInbox(t *testing.T) {
	h := Start(t, launchReady(""))
	caps := []string{proto.CapBotsV2, proto.CapOrchestrator, proto.CapBotTasks}
	phone := h.Owner(caps...)
	bot, home := startBot(phone, h, "Scout")
	other := createBot(phone, h, "Other")
	phone.Send(map[string]any{"type": "bot.update", "id": "set", "botId": bot, "patch": map[string]any{"access": "ask"}})
	waitBot(phone, "the bot asking", bot, func(b proto.BotInfo) bool { return b.Access == "ask" })
	if l := inboxListFor(phone, bot, map[string]any{"countOnly": true}); l.Counts != (proto.TaskCounts{}) || len(l.Rows) != 0 {
		t.Fatalf("the inbox before any work: %+v", l)
	}

	phone.Prompt(home, `mcp delegate_task {"task":"run ls","title":"Look","project":"`+h.Repo+`"}`)
	ask := phone.WaitFor("the worker's ask", asked)
	// The ask reaches the phone before the task holds it, so only then is the inbox polled.
	var row proto.TaskRow
	var held proto.BotTaskDetail
	h.eventually("the task waiting on its owner", func() bool {
		l := inboxListFor(phone, bot, map[string]any{"group": "needs"})
		if len(l.Rows) != 1 {
			return false
		}
		row = l.Rows[0]
		held = inboxRequest[proto.BotTaskDetail](phone, "bot.task.detail", bot, row.TaskID, nil)
		return held.Delegation.Ask != nil
	})
	task := row.TaskID
	if row.Title != "Look" || row.Group != "needs" {
		t.Fatalf("the needs row: %+v", row)
	}
	d := held.Delegation
	if d.TaskID != task || d.Title != "Look" || d.Ask.RequestID != ask.Request.RequestID || d.Ask.Command != "ls" || d.Ask.AgentID != d.ChildID {
		t.Fatalf("the waiting task: %+v ask %+v", d, d.Ask)
	}
	if !strings.Contains(held.Brief, "run ls") || held.CommentCount != 0 {
		t.Fatalf("the task's detail: %+v", held)
	}
	all := inboxListFor(phone, bot, nil)
	if r, ok := inboxRowOf(all, task); !ok || r.Group != "needs" || all.Counts.Needs != 1 || all.Counts.Working != 0 || all.Counts.Done != 0 {
		t.Fatalf("every group: %+v", all)
	}
	if _, ok := inboxRowOf(inboxListFor(phone, bot, map[string]any{"group": "working"}), task); ok {
		t.Fatal("the waiting task is also working")
	}
	if l := inboxListFor(phone, bot, map[string]any{"countOnly": true}); l.Counts.Needs != 1 || len(l.Rows) != 0 {
		t.Fatalf("the badge while it waits: %+v", l)
	}

	activity := func(p *Phone) proto.BotTaskActivity {
		return inboxRequest[proto.BotTaskActivity](p, "bot.task.activity", bot, task, nil)
	}
	var events []proto.TaskEvent
	h.eventually("the ask in the task's activity", func() bool {
		events = activity(phone).Events
		return slices.ContainsFunc(events, func(e proto.TaskEvent) bool {
			return e.Kind == "permission" && e.RequestID == ask.Request.RequestID
		})
	})
	if !slices.Contains(eventKinds(events), "created") || !newestFirst(events) {
		t.Fatalf("the activity while it waits: %+v", events)
	}

	comment := func(id, text string) proto.TaskComment {
		return inboxRequest[proto.BotTaskComment](phone, "bot.task.comment", bot, task, map[string]any{"commentId": id, "text": text}).Comment
	}
	comments := func(p *Phone, fields map[string]any) proto.BotTaskComments {
		return inboxRequest[proto.BotTaskComments](p, "bot.task.comments", bot, task, fields)
	}
	first := comment("note-1", "Keep it small")
	if first.ID == "" || first.AuthorKind != "owner" || first.Text != "Keep it small" || first.CreatedAt == 0 {
		t.Fatalf("the comment: %+v", first)
	}
	if again := comment("note-1", "Keep it small"); again != first {
		t.Fatalf("the retried comment %+v is not %+v", again, first)
	}
	second := comment("note-2", "Then say what you found")
	if second.ID == first.ID || second.AuthorKind != "owner" {
		t.Fatalf("the second comment: %+v", second)
	}
	page := comments(phone, map[string]any{"limit": 1})
	if len(page.Comments) != 1 || page.Comments[0] != second || page.Cursor == "" {
		t.Fatalf("the newest comment: %+v", page)
	}
	if rest := comments(phone, map[string]any{"limit": 1, "cursor": page.Cursor}); len(rest.Comments) != 1 || rest.Comments[0] != first {
		t.Fatalf("the older comment: %+v", rest)
	}

	refused := func(typ string, fields map[string]any) {
		t.Helper()
		id := "not-its-" + typ
		msg := map[string]any{"type": typ, "id": id, "botId": other, "taskId": task}
		maps.Copy(msg, fields)
		phone.Send(msg)
		if m := phone.WaitFor("the refusal of "+id, func(m Message) bool { return m.ID == id }); m.Type != "error" {
			t.Fatalf("%s through another bot: %s", typ, m.Raw)
		}
	}
	refused("bot.task.detail", nil)
	refused("bot.task.activity", nil)
	refused("bot.task.comments", nil)
	refused("bot.task.comment", map[string]any{"commentId": "note-x", "text": "Wrong bot"})
	if l := inboxListFor(phone, other, nil); l.Counts != (proto.TaskCounts{}) || len(l.Rows) != 0 {
		t.Fatalf("the other bot's inbox: %+v", l)
	}
	if got := comments(phone, nil).Comments; !slices.Equal(got, []proto.TaskComment{second, first}) {
		t.Fatalf("comments after the refusals: %+v", got)
	}

	watch := h.Owner(caps...)
	if l := inboxListFor(watch, bot, map[string]any{"countOnly": true}); l.Counts.Needs != 1 {
		t.Fatalf("the watching badge: %+v", l)
	}
	resolve(phone, ask, map[string]any{"decision": "allow"})
	watch.WaitFor("the inbox told of the change", func(m Message) bool {
		var c proto.BotTasksChanged
		if m.Type != "bot.tasks.changed" || json.Unmarshal([]byte(m.Raw), &c) != nil {
			return false
		}
		return c.BotID == bot && (c.TaskID == task || c.TaskID == "")
	})
	h.eventually("the worker done", func() bool {
		_, ok := inboxRowOf(inboxListFor(phone, bot, map[string]any{"group": "done"}), task)
		return ok
	})
	h.eventually("the answer and the end in the activity", func() bool {
		kinds := eventKinds(activity(phone).Events)
		return slices.Contains(kinds, "answer") && slices.Contains(kinds, "done")
	})

	history := func(p *Phone) {
		t.Helper()
		done := inboxListFor(p, bot, map[string]any{"group": "done"})
		if r, ok := inboxRowOf(done, task); !ok || r.Group != "done" || r.Title != "Look" || done.Counts.Needs != 0 || done.Counts.Done != 1 {
			t.Fatalf("the done group: %+v", done)
		}
		if _, ok := inboxRowOf(inboxListFor(p, bot, map[string]any{"group": "needs"}), task); ok {
			t.Fatal("the done task still needs its owner")
		}
		if l := inboxListFor(p, bot, map[string]any{"countOnly": true}); l.Counts.Needs != 0 || l.Counts.Done != 1 || len(l.Rows) != 0 {
			t.Fatalf("the badge: %+v", l)
		}
		d := inboxRequest[proto.BotTaskDetail](p, "bot.task.detail", bot, task, nil)
		if d.Delegation.Status != "completed" || d.Delegation.Ask != nil || d.CommentCount != 2 || len(d.Steps) != 0 || !slices.Equal(d.Delegation.Steps, []proto.WorkStep{{Text: "ls", State: "done"}}) {
			t.Fatalf("the done task's detail: %+v", d)
		}
		if got := comments(p, nil).Comments; !slices.Equal(got, []proto.TaskComment{second, first}) {
			t.Fatalf("the comments: %+v", got)
		}
		events := activity(p).Events
		kinds := eventKinds(events)
		for _, want := range []string{"created", "permission", "answer", "comment", "done"} {
			if !slices.Contains(kinds, want) {
				t.Fatalf("no %s in the activity %+v", want, events)
			}
		}
		if !newestFirst(events) {
			t.Fatalf("the activity is not newest first: %+v", events)
		}
	}
	history(phone)
	h.Restart()
	history(h.Owner(caps...))
}

func TestTaskInboxFollowsADelegatedWorkerOnALinkedHost(t *testing.T) {
	mac, host := linkedHost(t)
	caps := []string{proto.CapBotsV2, proto.CapOrchestrator, proto.CapBotTasks}
	p := mac.Owner(caps...)
	bot := createBot(p, mac, "Builder")
	home := moveBot(p, bot, "devbox", func(b proto.BotInfo) bool { return strings.HasPrefix(b.HomeAgentID, "devbox/") }).HomeAgentID
	p.Prompt(home, `mcp delegate_task {"task":"build it","title":"Build","project":"`+host.Repo+`"}`)
	botSaid(mac, p, bot, "taskId")
	var task string
	mac.eventually("the task on devbox to finish", func() bool {
		page := inboxListFor(p, bot, nil)
		if len(page.Rows) != 1 || page.Rows[0].Group != proto.TaskDone || page.Rows[0].Title != "Build" {
			return false
		}
		task = page.Rows[0].TaskID
		return true
	})
	d := inboxRequest[proto.BotTaskDetail](p, "bot.task.detail", bot, task, nil).Delegation
	if d.ParentID != home || !strings.HasPrefix(d.ChildID, "devbox/") || d.TaskID != task {
		t.Fatalf("the task as seen from its owner's host: %+v", d)
	}
	note := inboxRequest[proto.BotTaskComment](p, "bot.task.comment", bot, task, map[string]any{"commentId": "remote1", "text": "Ship it"}).Comment
	activity := inboxRequest[proto.BotTaskActivity](p, "bot.task.activity", bot, task, nil)
	if !slices.Contains(eventKinds(activity.Events), "comment") {
		t.Fatalf("missing linked comment: %+v", activity)
	}
	there := host.Owner(caps...)
	got := inboxRequest[proto.BotTaskComments](there, "bot.task.comments", bot, strings.TrimPrefix(task, "devbox/"), nil)
	if !slices.Equal(got.Comments, []proto.TaskComment{note}) {
		t.Fatalf("the comment reached the wrong host: %+v", got)
	}
}
