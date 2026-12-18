package orch

import (
	"cmp"
	"encoding/base64"
	"encoding/json"
	"math"
	"slices"
	"strconv"
	"strings"

	"pocketd/internal/proto"
)

// InboxTask is a worker task as a bot's inbox groups it.
type InboxTask struct {
	Delegation
	Group string
}

// TaskGroup is the inbox group of task t; asking says its worker waits on an open question or permission.
func TaskGroup(t Delegation, asking bool) string {
	switch {
	case t.Status == TaskCompleted:
		return proto.TaskDone
	case t.Status == TaskFailed:
		return proto.TaskFailed
	case t.Status == TaskCancelled:
		return proto.TaskStopped
	case t.Status == TaskQueued && t.AwaitsStart, t.Running() && asking:
		return proto.TaskNeeds
	case t.Status == TaskQueued:
		return proto.TaskTodo
	}
	return proto.TaskWorking
}

// IsWorker says t is work a bot's session gave a worker of its own, not a job it handed to another bot or Home chat.
func IsWorker(t Delegation) bool { return t.BotID == "" && !t.Home() }

func inList(n int) string { return `(?` + strings.Repeat(`, ?`, n-1) + `)` }

func anyArgs(ids []string) []any {
	out := make([]any, len(ids))
	for i, id := range ids {
		out[i] = id
	}
	return out
}

// Workers are the worker tasks sessions parents delegated, queued ones with no child yet among them, grouped and in
// inbox order: by group, then newest first.
func (s *Store) Workers(parents []string) ([]InboxTask, error) {
	if len(parents) == 0 {
		return nil, nil
	}
	// Badge reads must not materialize briefs or full worker reports.
	rows, err := s.db.Query(`SELECT task_id, child_id, title, agent, status, awaits_start, created_at, settled_at,
		substr(summary, 1, 512), substr(error, 1, 512),
		pending_question != '' OR child_id IN (SELECT session_id FROM requests WHERE state = 'open')
		FROM delegations WHERE parent_id IN `+inList(len(parents))+` AND bot_id = '' AND isolation != ?`,
		append(anyArgs(parents), IsolationHome)...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []InboxTask
	for rows.Next() {
		var t InboxTask
		var asking bool
		if err := rows.Scan(&t.TaskID, &t.ChildID, &t.Title, &t.Agent, &t.Status, &t.AwaitsStart, &t.CreatedAt, &t.SettledAt,
			&t.Summary, &t.Error, &asking); err != nil {
			return nil, err
		}
		t.Group = TaskGroup(t.Delegation, asking)
		out = append(out, t)
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	slices.SortFunc(out, func(a, b InboxTask) int {
		return cmp.Or(cmp.Compare(groupRank(a.Group), groupRank(b.Group)), cmp.Compare(b.CreatedAt, a.CreatedAt), strings.Compare(a.TaskID, b.TaskID))
	})
	return out, nil
}

func groupRank(g string) int { return slices.Index(proto.TaskGroups, g) }

// Cursor is where a page of tasks, events or comments ends, tied to Scope: what was paged, as the bot, task and filter.
type cursor struct {
	Scope string `json:"s"`
	Rank  int    `json:"r,omitempty"`
	At    int64  `json:"a"`
	ID    string `json:"i"`
}

func (c cursor) String() string {
	b, _ := json.Marshal(c)
	return base64.RawURLEncoding.EncodeToString(b)
}

var errCursor = &Failure{Code: CodeInvalid, Message: "This page is out of date; load the list again"}

// readCursor is the cursor raw names, the start for ""; one of another scope is refused.
func readCursor(raw, scope string) (cursor, error) {
	if raw == "" {
		return cursor{Rank: -1, At: math.MaxInt64}, nil
	}
	var c cursor
	b, err := base64.RawURLEncoding.DecodeString(raw)
	if err != nil || json.Unmarshal(b, &c) != nil || c.Scope != scope {
		return cursor{}, errCursor
	}
	return c, nil
}

// after says a sorted (rank, at desc, id) row comes after c.
func (c cursor) after(rank int, at int64, id string) bool {
	return cmp.Or(cmp.Compare(rank, c.Rank), cmp.Compare(c.At, at), strings.Compare(id, c.ID)) > 0
}

// PageSize is limit, or the default page for 0.
func PageSize(limit int) int {
	if limit <= 0 {
		return proto.DefaultTaskPage
	}
	return min(limit, proto.MaxTaskPage)
}

// InboxPage counts tasks by group and pages those in group ("" for all) after cursor raw; next is "" on the last page.
// scope ties the cursor to the bot it lists.
func InboxPage(tasks []InboxTask, scope, group, raw string, limit int) (counts proto.TaskCounts, page []InboxTask, next string, err error) {
	scope += "\x00" + group
	c, err := readCursor(raw, scope)
	if err != nil {
		return counts, nil, "", err
	}
	limit = PageSize(limit)
	for _, t := range tasks {
		counts.Add(t.Group)
		if next != "" || group != "" && t.Group != group || !c.after(groupRank(t.Group), t.CreatedAt, t.TaskID) {
			continue
		}
		if len(page) == limit {
			last := page[len(page)-1]
			next = cursor{scope, groupRank(last.Group), last.CreatedAt, last.TaskID}.String()
			continue
		}
		page = append(page, t)
	}
	return counts, page, next, nil
}

// Rows are page as inbox rows: each with its worker's branch and what its row says under the title.
func (s *Store) Rows(page []InboxTask) []proto.TaskRow {
	branches := map[string]string{}
	var children []string
	for _, t := range page {
		if t.ChildID != "" {
			children = append(children, t.ChildID)
		}
	}
	if len(children) > 0 {
		if rows, err := s.db.Query(`SELECT id, branch FROM sessions WHERE id IN `+inList(len(children)), anyArgs(children)...); err == nil {
			for rows.Next() {
				var id, branch string
				if rows.Scan(&id, &branch) == nil {
					branches[id] = branch
				}
			}
			rows.Close()
		}
	}
	out := make([]proto.TaskRow, 0, len(page))
	for _, t := range page {
		out = append(out, proto.TaskRow{TaskID: t.TaskID, Title: t.Title, Group: t.Group, CreatedAt: t.CreatedAt, Preview: s.preview(t),
			UpdatedAt: t.SettledAt, Agent: t.Agent, Branch: branches[t.ChildID]})
	}
	return out
}

func (s *Store) preview(t InboxTask) string {
	switch t.Group {
	case proto.TaskDone:
		return excerpt(t.Summary, 160)
	case proto.TaskFailed:
		return excerpt(t.Error, 160)
	case proto.TaskTodo:
		return "Waiting for a worker slot"
	case proto.TaskNeeds:
		if t.Status == TaskQueued {
			return "Start a worker on this?"
		}
		open, _ := s.Requests(t.ChildID, "open")
		for _, r := range open {
			return askTitle(r)
		}
	case proto.TaskWorking:
		steps, _, _ := s.Work(t.Delegation)
		for _, st := range steps {
			if st.State == "cur" {
				return st.Text
			}
		}
		if len(steps) > 0 {
			return steps[len(steps)-1].Text
		}
		return "Starting"
	}
	return ""
}

// Keep only offered labels. Free-form answers may contain private input.
func questionChoices(raw json.RawMessage, answers map[string]string) (string, string) {
	var q struct {
		Questions []struct {
			Question string
			Options  []struct{ Label string }
		}
	}
	json.Unmarshal(raw, &q)
	var choices, picked []string
	for _, question := range q.Questions {
		for _, option := range question.Options {
			if option.Label != "" {
				choices = append(choices, option.Label)
				if answers[question.Question] == option.Label {
					picked = append(picked, option.Label)
				}
			}
		}
	}
	return excerpt(strings.Join(choices, " · "), 600), excerpt(strings.Join(picked, " · "), 600)
}

func askTitle(r Request) string {
	if r.Kind == "question" {
		return excerpt(QuestionText(r.Payload), 160)
	}
	var p Permission
	json.Unmarshal(r.Payload, &p)
	return excerpt("Wants to run "+p.Command, 160)
}

// excerpt is text on one line, cut to n runes.
func excerpt(text string, n int) string {
	return boundedText(strings.Join(strings.Fields(text), " "), n)
}

func boundedText(text string, n int) string {
	if r := []rune(text); len(r) > n {
		return string(r[:n-1]) + "…"
	}
	return text
}

// Steps returns the full checklist. Without a checklist the delegation still carries
// the latest tool calls, but those cannot tell the owner how much work remains.
func (s *Store) Steps(t Delegation) []proto.WorkStep {
	list := s.taskList(t)
	steps := make([]proto.WorkStep, 0, len(list))
	for _, i := range list {
		steps = append(steps, listStep(i, t.Status))
	}
	return steps
}

// bounds is the time task t's own work lies in: from its creation to its settling.
func bounds(t Delegation) (from, until int64) {
	until = math.MaxInt64
	if t.SettledAt > 0 {
		until = t.SettledAt
	}
	return t.CreatedAt, until
}

// Activity is what happened to task t, in no order: its milestones, what its worker recorded, the questions and
// permissions it asked, and comments.
func (s *Store) Activity(t Delegation, comments []proto.TaskComment) ([]proto.TaskEvent, error) {
	id := "task:" + t.TaskID
	out := []proto.TaskEvent{{ID: id + ":created", Time: t.CreatedAt, Kind: proto.EventCreated, Title: "Created", Text: excerpt(t.Brief, 600)}}
	if t.Status == TaskQueued {
		title := "Waiting for a worker slot"
		if t.AwaitsStart {
			title = "Waiting for you to start it"
		}
		out = append(out, proto.TaskEvent{ID: id + ":queued", Time: t.CreatedAt, Kind: proto.EventQueued, Title: title})
	}
	if t.ChildID != "" {
		if child, err := s.Session(t.ChildID); err == nil && child != nil {
			out = append(out, proto.TaskEvent{ID: id + ":started", Time: max(child.CreatedAt, t.CreatedAt), Kind: proto.EventStarted, Title: "Started on " + t.Agent, Text: child.Branch})
		}
	}
	switch t.Status {
	case TaskCompleted:
		out = append(out, proto.TaskEvent{ID: id + ":done", Time: t.SettledAt, Kind: proto.EventDone, Title: "Done", Text: boundedText(t.Summary, 600)})
	case TaskFailed:
		out = append(out, proto.TaskEvent{ID: id + ":failed", Time: t.SettledAt, Kind: proto.EventFailed, Title: "Failed", Text: excerpt(t.Error, 600)})
	case TaskCancelled:
		out = append(out, proto.TaskEvent{ID: id + ":stopped", Time: t.SettledAt, Kind: proto.EventStopped, Title: "Stopped", Text: excerpt(t.Error, 600)})
	}
	for _, c := range comments {
		title := "You commented"
		if c.AuthorKind == proto.AuthorBot {
			title = "The bot replied"
		}
		out = append(out, proto.TaskEvent{ID: "comment:" + c.ID, Time: c.CreatedAt, Kind: proto.EventComment, Title: title, Text: c.Text})
	}
	if t.ChildID == "" {
		return out, nil
	}
	work, err := s.workEvents(t)
	if err != nil {
		return nil, err
	}
	return append(out, work...), nil
}

// workEvents are what task t's worker recorded during the task: its tool calls, the changes to its task list, and the
// questions and permissions it asked with what came of them.
func (s *Store) workEvents(t Delegation) ([]proto.TaskEvent, error) {
	from, until := bounds(t)
	var out []proto.TaskEvent
	rows, err := s.db.Query(`SELECT id, kind, payload, state, created_at, closed_at, outcome, choice FROM requests WHERE session_id = ? AND created_at BETWEEN ? AND ?
        AND NOT EXISTS (SELECT 1 FROM delegations d WHERE d.child_id = requests.session_id AND d.task_id != ?
        AND d.created_at <= requests.created_at AND (d.settled_at = 0 OR d.settled_at >= requests.created_at))`, t.ChildID, from, until, t.TaskID)
	if err != nil {
		return nil, err
	}
	for rows.Next() {
		var r Request
		var payload string
		if err := rows.Scan(&r.ID, &r.Kind, &payload, &r.State, &r.CreatedAt, &r.ClosedAt, &r.Outcome, &r.Choice); err != nil {
			rows.Close()
			return nil, err
		}
		r.Payload = json.RawMessage(payload)
		kind, result, choices := proto.EventPermission, r.State, ""
		if r.Kind == "question" {
			kind = proto.EventQuestion
			choices, _ = questionChoices(r.Payload, nil)
		}
		if r.ClosedAt != 0 && r.Outcome != "" {
			result = r.Outcome
			title := "Answered"
			if result == proto.AnswerGone {
				title = "Request expired"
			}
			if kind == proto.EventQuestion && result == proto.AnswerOnce {
				result = "answered"
			}
			out = append(out, proto.TaskEvent{ID: "answer:" + r.ID, Time: r.ClosedAt, Kind: proto.EventAnswer, Title: title, Result: result, Text: r.Choice, RequestID: r.ID})
		}
		out = append(out, proto.TaskEvent{ID: "ask:" + r.ID, Time: r.CreatedAt, Kind: kind, Title: askTitle(r), Text: choices, Result: result, RequestID: r.ID})
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return nil, err
	}
	// Read in sequence so the checklist comparison survives page boundaries. Only the
	// compact events need to stay in memory, even for a worker with large tool outputs.
	items, err := s.db.Query(`SELECT body`+workerItems+` AND kind IN ('tool', 'tasks') ORDER BY seq`, t.ChildID, from, until, t.TaskID)
	if err != nil {
		return nil, err
	}
	defer items.Close()
	var was map[string]string
	for items.Next() {
		var body []byte
		if err := items.Scan(&body); err != nil {
			return nil, err
		}
		var it proto.Item
		if err := json.Unmarshal(body, &it); err != nil {
			return nil, err
		}
		switch {
		case it.Kind == "tool" && it.Call != nil:
			e := proto.TaskEvent{ID: "tool:" + it.ID, Time: it.Ts, Kind: proto.EventTool, Title: toolText(it.Call.Name, it.Call.Detail), Result: it.Call.Status}
			if d := it.Call.Detail; d.Kind == "edit" || d.Kind == "write" || d.Kind == "read" {
				e.File = d.Path
			}
			out = append(out, e)
		case it.Kind == "tasks":
			now := map[string]string{}
			for n, i := range it.Tasks {
				now[i.Text] = i.Status
				if was[i.Text] == i.Status || i.Status == "pending" {
					continue
				}
				title := "Working on " + i.Text
				if i.Status == "completed" {
					title = "Finished " + i.Text
				}
				out = append(out, proto.TaskEvent{ID: "step:" + it.ID + ":" + strconv.Itoa(n), Time: it.Ts, Kind: proto.EventStep, Title: excerpt(title, 160)})
			}
			was = now
		}
	}
	return out, items.Err()
}

// PageEvents sorts events newest first and pages those after cursor raw; next is "" on the last page. Events of the
// same id keep the last one.
func PageEvents(events []proto.TaskEvent, scope, raw string, limit int) ([]proto.TaskEvent, string, error) {
	c, err := readCursor(raw, scope)
	if err != nil {
		return nil, "", err
	}
	limit = PageSize(limit)
	byID := map[string]int{}
	var all []proto.TaskEvent
	for _, e := range events {
		if i, ok := byID[e.ID]; ok {
			all[i] = e
			continue
		}
		byID[e.ID] = len(all)
		all = append(all, e)
	}
	slices.SortFunc(all, func(a, b proto.TaskEvent) int {
		return cmp.Or(cmp.Compare(b.Time, a.Time), strings.Compare(b.ID, a.ID))
	})
	var page []proto.TaskEvent
	for _, e := range all {
		if !c.comesAfterCursor(e.Time, e.ID) {
			continue
		}
		if len(page) == limit {
			last := page[len(page)-1]
			return page, cursor{Scope: scope, At: last.Time, ID: last.ID}.String(), nil
		}
		page = append(page, e)
	}
	return page, "", nil
}

// comesAfterCursor says a row sorted by (at desc, id desc) comes after c.
func (c cursor) comesAfterCursor(at int64, id string) bool {
	return cmp.Or(cmp.Compare(c.At, at), strings.Compare(c.ID, id)) > 0
}
