package wsserver

import (
	"encoding/json"
	"strconv"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// tasksPhone is a second client of h's server, one that offers bot.tasks.v1.
func tasksPhone(t *testing.T, h *botsHost) *phone {
	t.Helper()
	p := &phone{t: t, url: h.p.url}
	ws, _, err := p.dial(nil)
	if err != nil {
		t.Fatal(err)
	}
	p.ws = ws
	helloWith(p, proto.CapBotsV2, proto.CapBotTasks)
	return p
}

func (p *phone) ask(id string, msg map[string]any) map[string]any {
	p.t.Helper()
	msg["id"] = id
	raw, _ := json.Marshal(msg)
	p.send(string(raw))
	for range 100 {
		if m := p.recv(); m["id"] == id {
			return m
		}
	}
	p.t.Fatalf("no reply to %s", id)
	return nil
}

// inbox is a server whose bot b's Home chat h1 held one worker for its owner's Start and handed a job to another bot.
func inbox(t *testing.T) (*botsHost, *Server, botstore.Bot) {
	t.Helper()
	h, s, b := chatting(t)
	run, err := s.Bots.NewRun(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Approver: botstore.Owner}, "sid", 1)
	if err != nil || s.Bots.Bind(run.ID, "t-h1", "h1") != nil {
		t.Fatal(err)
	}
	if _, err := s.Orch.Store().DB().Exec(`INSERT INTO delegations (task_id, parent_id, title, brief, status, awaits_start, created_at) VALUES ('w1', 'h1', 'Fix uploads', 'Make them retry', 'queued', 1, 5);
		INSERT INTO delegations (task_id, parent_id, child_id, title, status, isolation, bot_id, created_at) VALUES ('hand', 'h1', 'other-home', 'Ask QA', 'working', 'home', 'bot_qa', 6)`); err != nil {
		t.Fatal(err)
	}
	s.Orch.OnChange = s.OrchChanged
	return h, s, b
}

func TestTheTaskVerbsNeedTheirCap(t *testing.T) {
	h, _, b := inbox(t)
	if r := h.ask("l", map[string]any{"type": "bot.tasks.list", "botId": b.ID}); r["type"] != "error" {
		t.Fatalf("without bot.tasks.v1: %v", r)
	}
}

func TestTheInboxListsABotsWorkersAndAnswersOnlyForThem(t *testing.T) {
	h, _, b := inbox(t)
	p := tasksPhone(t, h)
	r := p.ask("l", map[string]any{"type": "bot.tasks.list", "botId": b.ID})
	rows, _ := r["rows"].([]any)
	if r["type"] != "bot.tasks.list" || len(rows) != 1 || rows[0].(map[string]any)["taskId"] != "w1" || rows[0].(map[string]any)["group"] != proto.TaskNeeds {
		t.Fatalf("list = %v", r)
	}
	if counts := r["counts"].(map[string]any); counts["needs"] != 1.0 || counts["working"] != 0.0 {
		t.Fatalf("counts = %v", counts)
	}
	if r := p.ask("c", map[string]any{"type": "bot.tasks.list", "botId": b.ID, "countOnly": true}); len(r["rows"].([]any)) != 0 || r["counts"].(map[string]any)["needs"] != 1.0 {
		t.Fatalf("count only = %v", r)
	}
	d := p.ask("d", map[string]any{"type": "bot.task.detail", "botId": b.ID, "taskId": "w1"})
	if d["type"] != "bot.task.detail" || d["brief"] != "Make them retry" || d["delegation"].(map[string]any)["queuedFor"] != proto.QueuedForStart {
		t.Fatalf("detail = %v", d)
	}
	for _, task := range []string{"hand", "nope"} {
		if r := p.ask("x"+task, map[string]any{"type": "bot.task.detail", "botId": b.ID, "taskId": task}); r["type"] != "error" || r["code"] != orch.CodeNotFound {
			t.Fatalf("%s: %v", task, r)
		}
	}
	if r := p.ask("gone", map[string]any{"type": "bot.tasks.list", "botId": "bot_gone"}); r["code"] != proto.CodeUnknownBot {
		t.Fatalf("a bot that is gone: %v", r)
	}
}

func TestLeavingAndReopeningTheTaskInboxChangesItsSubscription(t *testing.T) {
	h, s, b := inbox(t)
	p := tasksPhone(t, h)
	for i, want := range []string{b.ID, "", b.ID} {
		r := p.ask(strconv.Itoa(i), map[string]any{"type": "bot.tasks.list", "botId": b.ID, "unwatch": want == ""})
		if r["type"] != "bot.tasks.list" {
			t.Fatal(r)
		}
		var got string
		s.taskFeeds.Range(func(key, _ any) bool {
			c := key.(*conn)
			c.tasksMu.Lock()
			got = c.tasksBot
			c.tasksMu.Unlock()
			return false
		})
		if got != want {
			t.Fatalf("step %d watching %q, want %q", i, got, want)
		}
	}
}

func TestTaskCommentsWithoutALimitReturnOnePage(t *testing.T) {
	h, s, b := inbox(t)
	n := orch.PageSize(0)
	for i := range n + 1 {
		_, _, err := s.Orch.Store().PutComment("w1", proto.TaskComment{ID: strconv.Itoa(i), AuthorKind: proto.AuthorOwner, AuthorID: "owner", Text: "hello", CreatedAt: int64(i)})
		if err != nil {
			t.Fatal(err)
		}
	}
	p := tasksPhone(t, h)
	r := p.ask("comments", map[string]any{"type": "bot.task.comments", "botId": b.ID, "taskId": "w1"})
	comments, _ := r["comments"].([]any)
	cursor, _ := r["cursor"].(string)
	if len(comments) != n || cursor == "" {
		t.Fatalf("got %d comments, cursor %q, want %d and a cursor", len(comments), cursor, n)
	}
}

func TestACommentRetriedSavesOnceAndTellsTheWatchers(t *testing.T) {
	h, s, b := inbox(t)
	p := tasksPhone(t, h)
	p.ask("l", map[string]any{"type": "bot.tasks.list", "botId": b.ID, "countOnly": true})
	post := map[string]any{"type": "bot.task.comment", "botId": b.ID, "taskId": "w1", "commentId": "c1", "text": "Keep the old endpoint"}
	first := p.ask("p1", post)
	if first["type"] != "bot.task.comment" || first["comment"].(map[string]any)["authorKind"] != proto.AuthorOwner {
		t.Fatalf("comment = %v", first)
	}
	changed := p.recvType("bot.tasks.changed")
	if changed["botId"] != b.ID || changed["taskId"] != "w1" {
		t.Fatalf("changed = %v", changed)
	}
	again := p.ask("p2", post)
	if again["comment"].(map[string]any)["createdAt"] != first["comment"].(map[string]any)["createdAt"] {
		t.Fatalf("retry = %v, first %v", again, first)
	}
	post["text"] = "Something else"
	if r := p.ask("p3", post); r["code"] != orch.CodeConflict {
		t.Fatalf("a reused id: %v", r)
	}
	if n, _ := s.Orch.Store().CommentCount("w1"); n != 1 {
		t.Fatalf("comments = %d", n)
	}
	r := p.ask("cs", map[string]any{"type": "bot.task.comments", "botId": b.ID, "taskId": "w1"})
	if cs := r["comments"].([]any); len(cs) != 1 {
		t.Fatalf("comments = %v", r)
	}
	a := p.ask("a", map[string]any{"type": "bot.task.activity", "botId": b.ID, "taskId": "w1"})
	if es := a["events"].([]any); len(es) != 3 || es[0].(map[string]any)["id"] != "comment:c1" {
		t.Fatalf("activity = %v", a)
	}
	other, err := s.Bots.CreateBot(botstore.Bot{Name: "QA"}, nil, nil, 2)
	if err != nil {
		t.Fatal(err)
	}
	if r := p.ask("o", map[string]any{"type": "bot.task.comments", "botId": other.ID, "taskId": "w1"}); r["code"] != orch.CodeNotFound {
		t.Fatalf("another bot read the discussion: %v", r)
	}
}
