package mcp

import (
	"context"
	"crypto/rand"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

func init() { botToolLists = append(botToolLists, taskCommentTools) }

func taskCommentTools() []Tool {
	return []Tool{
		{Name: "task_comments", Group: "bots",
			Description: "Bots only. Read the discussion the owner and you had on one of your workers' tasks, newest first. A worker reads only its own task's. Pass the cursor it returns to read older comments.",
			Schema:      `{"type":"object","required":["taskId"],"properties":{"taskId":{"type":"string"},"cursor":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":100}}}`,
			Run:         taskComments},
		{Name: "task_comment", Group: "bots",
			Description: "Bots only. Reply in the discussion of one of your workers' tasks; the owner sees it on the task. It answers no question or permission and starts no work. A worker posts only on its own task. Send the same commentId again to retry without posting twice.",
			Schema:      `{"type":"object","required":["taskId","text"],"properties":{"taskId":{"type":"string"},"text":{"type":"string","maxLength":8000},"commentId":{"type":"string","description":"Your own id for this comment, letters, digits, - and _."}}}`,
			Run:         postTaskComment},
	}
}

// commentedTask is task id as the calling bot may read and write its discussion: one of its own workers' tasks, or
// for a worker, only its own.
func commentedTask(c *Call, id string) (bot string, t orch.Delegation, err error) {
	_, run, err := callerRun(c)
	if err != nil {
		return "", t, err
	}
	bot = run.BotID
	if t, err = c.Host.Engine().Store().BotWorker(c.Host.BotStore(), bot, id); err != nil {
		return "", t, err
	}
	if run.Kind == botstore.KindWorker && (t.ChildID != c.Caller.ID || !t.Running()) {
		return "", t, fail(orch.CodeNotFound, "This bot has no such task")
	}
	return bot, t, nil
}

func taskComments(_ context.Context, c *Call) (any, error) {
	var p struct {
		TaskID string `json:"taskId"`
		Cursor string `json:"cursor"`
		Limit  int    `json:"limit"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	bot, t, err := commentedTask(c, p.TaskID)
	if err != nil {
		return nil, err
	}
	page, next, err := c.Host.Engine().Store().Comments(t.TaskID, bot+"\x00"+t.TaskID, p.Cursor, orch.PageSize(p.Limit))
	if err != nil {
		return nil, err
	}
	return map[string]any{"taskId": t.TaskID, "comments": page, "cursor": next}, nil
}

func postTaskComment(_ context.Context, c *Call) (any, error) {
	var p struct {
		TaskID    string `json:"taskId"`
		Text      string `json:"text"`
		CommentID string `json:"commentId"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	if p.CommentID == "" {
		p.CommentID = "bot-" + rand.Text()
	}
	if !proto.ValidLocalID(p.CommentID) || !proto.ValidTaskComment(p.Text) {
		return nil, fail(orch.CodeInvalid, "A comment needs text, up to 8000 bytes, and a commentId of letters, digits, - and _")
	}
	bot, t, err := commentedTask(c, p.TaskID)
	if err != nil {
		return nil, err
	}
	return c.Host.Engine().Comment(t.TaskID, proto.TaskComment{ID: p.CommentID, AuthorKind: proto.AuthorBot, AuthorID: bot, Text: p.Text, CreatedAt: time.Now().UnixMilli()})
}
