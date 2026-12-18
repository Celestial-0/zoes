package orch

import (
	"cmp"
	"database/sql"
	"encoding/json"
	"errors"
	"log"
	"path"
	"slices"
	"strings"

	"pocketd/internal/bots"
	"pocketd/internal/proto"
)

// Consecutive tasks can share a child and even the millisecond at their boundary.
// Omit an item when its timestamp alone cannot tell us which task owns it.
const workerItems = ` FROM items WHERE session_id = ? AND parent_tool = '' AND ts BETWEEN ? AND ?
 AND NOT EXISTS (SELECT 1 FROM delegations d WHERE d.child_id = items.session_id AND d.task_id != ?
 AND d.created_at <= items.ts AND (d.settled_at = 0 OR d.settled_at >= items.ts))`

// Work is what task t's child has been doing for it: its latest steps, how many came before them, and how many there
// are. They are the child's task list, else the tools it ran itself.
func (s *Store) Work(t Delegation) (steps []proto.WorkStep, earlier, total int) {
	if t.ChildID == "" {
		return nil, 0, 0
	}
	if list := s.taskList(t); len(list) > 0 {
		return listSteps(list, t.Status)
	}
	from, until := bounds(t)
	const during = workerItems + ` AND kind = 'tool'`
	calls, err := s.queryItems(`SELECT body`+during+` ORDER BY seq DESC LIMIT ?`, t.ChildID, from, until, t.TaskID, proto.MaxSteps)
	if err == nil && len(calls) > 0 {
		// Up to the newest one read: the worker may have written another since.
		err = s.db.QueryRow(`SELECT count(*)`+during+` AND seq <= ?`, t.ChildID, from, until, t.TaskID, calls[0].Seq).Scan(&total)
	}
	if err != nil {
		log.Printf("orch: steps of %s: %v", t.TaskID, err)
		return nil, 0, 0
	}
	slices.Reverse(calls)
	steps = toolSteps(calls, t.Status)
	return steps, total - len(steps), total
}

// taskList is the latest task list task t's child wrote during the task; nil for none.
func (s *Store) taskList(t Delegation) []proto.TaskItem {
	if t.ChildID == "" {
		return nil
	}
	from, until := bounds(t)
	var body []byte
	err := s.db.QueryRow(`SELECT body`+workerItems+` AND kind = 'tasks' ORDER BY seq DESC LIMIT 1`,
		t.ChildID, from, until, t.TaskID).Scan(&body)
	if err != nil {
		if !errors.Is(err, sql.ErrNoRows) {
			log.Printf("orch: steps of %s: %v", t.TaskID, err)
		}
		return nil
	}
	var list proto.Item
	json.Unmarshal(body, &list)
	return list.Tasks
}

// listSteps is the part of a task list around the step under way: it, the one after it, and those before.
func listSteps(list []proto.TaskItem, status string) (steps []proto.WorkStep, earlier, total int) {
	at := slices.IndexFunc(list, func(i proto.TaskItem) bool { return i.Status == "in_progress" })
	if at < 0 {
		at = slices.IndexFunc(list, func(i proto.TaskItem) bool { return i.Status != "completed" })
	}
	end := len(list)
	if at >= 0 {
		end = min(end, at+2)
	}
	start := max(0, end-proto.MaxSteps)
	for _, i := range list[start:end] {
		steps = append(steps, listStep(i, status))
	}
	return steps, start, len(list)
}

func listStep(i proto.TaskItem, status string) proto.WorkStep {
	state := "todo"
	switch i.Status {
	case "completed":
		state = "done"
	case "in_progress":
		state = underWay(status)
	}
	return proto.WorkStep{Text: i.Text, State: state}
}

func toolSteps(calls []proto.Item, status string) []proto.WorkStep {
	var steps []proto.WorkStep
	for i, it := range calls {
		if it.Call == nil {
			continue
		}
		state := "done"
		if it.Call.Status == "error" {
			state = "fail"
		}
		if it.Call.Status == "running" || status == TaskFailed && i == len(calls)-1 {
			state = underWay(status)
		}
		steps = append(steps, proto.WorkStep{Text: toolText(it.Call.Name, it.Call.Detail), State: state})
	}
	return steps
}

func underWay(status string) string {
	switch status {
	case TaskCompleted:
		return "done"
	case TaskFailed:
		return "fail"
	case TaskCancelled:
		return "todo"
	}
	return "cur"
}

func toolText(name string, d proto.ToolDetail) string {
	var text string
	switch d.Kind {
	case "shell":
		text = cmp.Or(d.Description, d.Command)
	case "read":
		text = "Read " + path.Base(d.Path)
	case "edit", "write":
		text = "Edit " + path.Base(d.Path)
	case "search":
		text = "Search for " + d.Query
	default:
		text = cmp.Or(d.Description, d.Name, name)
	}
	text, _, _ = strings.Cut(strings.TrimSpace(text), "\n")
	if r := []rune(text); len(r) > 80 {
		text = string(r[:80]) + "…"
	}
	return text
}

// Permission is the payload of a permission ask's Request. Rule is the command "always" saves for a bot, "" for none.
type Permission struct {
	Command string `json:"command"`
	Rule    string `json:"rule,omitempty"`
}

// PermissionOf is what req asks to do: the command to run, else the tool's use in words.
func PermissionOf(req proto.PermissionRequest) Permission {
	rule, _ := bots.AllowRule(req.Detail.Command)
	return Permission{cmp.Or(req.Detail.Command, toolText(req.ToolName, req.Detail)), rule}
}

// AskOf is the oldest permission session waits on, nil for none.
func (s *Store) AskOf(session string) *proto.WorkAsk {
	open, err := s.Requests(session, "open")
	if err != nil {
		log.Printf("orch: asks of %s: %v", session, err)
	}
	for _, r := range open {
		if r.Kind == "question" {
			continue
		}
		var p Permission
		json.Unmarshal(r.Payload, &p)
		return &proto.WorkAsk{RequestID: r.ID, AgentID: session, Command: p.Command}
	}
	return nil
}

// EndHandoff gives the item of hand-off task in session, a chat no longer running, the state the hand-off came to.
func (s *Store) EndHandoff(session, task, state string) error {
	return s.Tx(func(tx *Tx) error {
		var epoch int64
		var body []byte
		err := tx.QueryRow(`SELECT epoch, body FROM items WHERE session_id = ? AND kind = 'handoff' AND json_extract(CAST(body AS TEXT), '$.taskId') = ?`, session, task).Scan(&epoch, &body)
		if errors.Is(err, sql.ErrNoRows) {
			return nil
		}
		var it proto.Item
		if err == nil {
			err = json.Unmarshal(body, &it)
		}
		if err != nil || it.Handoff.State == state {
			return err
		}
		it.Handoff.State = state
		return putItem(tx, session, epoch, it)
	})
}

// DropAsks marks the asks pocketd left open when it last stopped as gone: nothing waits for their answer any more.
// Those of a linked host (a tagged id) may still wait there.
func (s *Store) DropAsks() error {
	_, err := s.db.Exec(`UPDATE items SET body = json_remove(json_set(CAST(body AS TEXT), '$.answer', '` + proto.AnswerGone + `'), '$.of')
		WHERE kind = 'ask' AND session_id NOT LIKE '%/%'
		AND json_extract(CAST(body AS TEXT), '$.answer') IS NULL`)
	return err
}
