package orch

import (
	"database/sql"
	"errors"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

var errNoSuchTask = &Failure{Code: CodeNotFound, Message: "This bot has no such task"}

// BotWorker is task id of bot botID: a worker one of its sessions started, never a job handed to another bot.
// CodeNotFound when the bot has none by that id.
func (s *Store) BotWorker(bots *botstore.Store, botID, id string) (Delegation, error) {
	ts, err := s.Delegations(`task_id = ?`, id)
	if err != nil {
		return Delegation{}, err
	}
	if len(ts) != 1 || !IsWorker(ts[0]) {
		return Delegation{}, errNoSuchTask
	}
	if run, err := bots.RunOfAgent(ts[0].ParentID); err != nil || run.BotID != botID {
		return Delegation{}, errNoSuchTask
	}
	return ts[0], nil
}

var errCommentReused = &Failure{Code: CodeConflict, Message: "This comment id was already used for another comment"}

// PutComment saves comment c on task, and says whether it is new. Sent again with the same id, author and text it
// is the comment saved the first time; with anything else, the id is refused.
func (s *Store) PutComment(task string, c proto.TaskComment) (proto.TaskComment, bool, error) {
	if !proto.ValidTaskComment(c.Text) || c.ID == "" || task == "" {
		return proto.TaskComment{}, false, refuse(CodeInvalid, "A comment needs text, up to 8000 bytes")
	}
	added := false
	err := s.Tx(func(tx *Tx) error {
		var was proto.TaskComment
		err := tx.QueryRow(`SELECT id, author_kind, author_id, body, created_at FROM task_comments WHERE task_id = ? AND id = ?`, task, c.ID).
			Scan(&was.ID, &was.AuthorKind, &was.AuthorID, &was.Text, &was.CreatedAt)
		switch {
		case err == nil && was.AuthorKind == c.AuthorKind && was.AuthorID == c.AuthorID && was.Text == c.Text:
			c = was
			return nil
		case err == nil:
			return errCommentReused
		case !errors.Is(err, sql.ErrNoRows):
			return err
		}
		added = true
		_, err = tx.Exec(`INSERT INTO task_comments (task_id, id, author_kind, author_id, body, created_at) VALUES (?, ?, ?, ?, ?, ?)`,
			task, c.ID, c.AuthorKind, c.AuthorID, c.Text, c.CreatedAt)
		return err
	})
	if err != nil {
		return proto.TaskComment{}, false, err
	}
	return c, added, nil
}

// Comments is a page of task's comments, newest first, after cursor raw (scope ties it to the task); next is "" on
// the last page. limit 0 reads them all.
func (s *Store) Comments(task, scope, raw string, limit int) (page []proto.TaskComment, next string, err error) {
	c, err := readCursor(raw, scope)
	if err != nil {
		return nil, "", err
	}
	n := -1
	if limit > 0 {
		n = PageSize(limit) + 1
	}
	rows, err := s.db.Query(`SELECT id, author_kind, author_id, body, created_at FROM task_comments WHERE task_id = ? AND (created_at < ? OR created_at = ? AND id < ?)
		ORDER BY created_at DESC, id DESC LIMIT ?`, task, c.At, c.At, c.ID, n)
	if err != nil {
		return nil, "", err
	}
	defer rows.Close()
	for rows.Next() {
		var m proto.TaskComment
		if err := rows.Scan(&m.ID, &m.AuthorKind, &m.AuthorID, &m.Text, &m.CreatedAt); err != nil {
			return nil, "", err
		}
		page = append(page, m)
	}
	if limit > 0 && len(page) > PageSize(limit) {
		page = page[:PageSize(limit)]
		last := page[len(page)-1]
		next = cursor{Scope: scope, At: last.CreatedAt, ID: last.ID}.String()
	}
	return page, next, rows.Err()
}

// CommentCount is how many comments task has.
func (s *Store) CommentCount(task string) (int, error) {
	var n int
	err := s.db.QueryRow(`SELECT count(*) FROM task_comments WHERE task_id = ?`, task).Scan(&n)
	return n, err
}

// DropComments deletes the comments of the tasks sessions parents delegated: a deleted bot's.
func (s *Store) DropComments(parents []string) error {
	if len(parents) == 0 {
		return nil
	}
	_, err := s.db.Exec(`DELETE FROM task_comments WHERE task_id IN (SELECT task_id FROM delegations WHERE parent_id IN `+inList(len(parents))+`)`, anyArgs(parents)...)
	return err
}

// Comment saves comment c on task as PutComment does, and has OnChange hear of a new one.
func (e *Engine) Comment(task string, c proto.TaskComment) (proto.TaskComment, error) {
	c, added, err := e.store.PutComment(task, c)
	if err == nil && added && e.OnChange != nil {
		e.OnChange(Change{Comments: []string{task}})
	}
	return c, err
}
