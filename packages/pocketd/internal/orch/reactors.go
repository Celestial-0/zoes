package orch

import (
	"encoding/json"
	"fmt"
	"log"
	"math"
	"strings"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/proto"
)

// OnTurn reacts to a session's turn starting or ending: a child prompted after it settled opens a follow-up, a child
// that settles finalizes its delegation, and a session that goes idle sends what waits for it.
func (e *Engine) OnTurn(c TurnChange) {
	busy := func(s string) bool { return s == "working" || s == "needsYou" }
	if busy(c.To) {
		// A compaction the user starts from idle isn't a turn of the task.
		if c.From != "" && !busy(c.From) && !c.Summary.Compacting {
			e.followUp(c.Session, c.Turn)
		}
		return
	}
	if c.To == "closed" {
		e.dropChildren(c.Session)
	}
	if c.To == "closed" || busy(c.From) {
		e.settleChild(c)
		// A session an agent started on its own counts against the Mac's limit while busy.
		e.pumpOthers("")
	}
	if busy(c.From) && c.To != "closed" {
		e.dispatch(Command{Kind: CmdParentIdle, Session: c.Session})
	}
	if c.To == "closed" && e.OnClosed != nil {
		e.OnClosed(c.Session)
	}
}

// dropChildren cancels a closed session's unsettled tasks and closes the sessions it delegated to, as nothing is
// left to read them. A stopping or starting pocketd skips it: its sessions end with it and come back on restore.
func (e *Engine) dropChildren(parent string) {
	e.mu.Lock()
	stopped := e.stopped
	e.mu.Unlock()
	if stopped {
		return
	}
	ts, err := e.store.Delegations(`parent_id = ? AND status IN ('queued', 'starting', 'working')`, parent)
	if err != nil {
		log.Printf("orch: tasks of %s: %v", parent, err)
	}
	for _, t := range ts {
		e.dispatch(NewCommand("", CmdDelegateCancel, parent, TaskPayload{TaskID: t.TaskID}))
	}
	kids, err := e.store.Sessions(`parent_id = ? AND relationship = 'subagent' AND closed_at = 0`, parent)
	if err != nil {
		log.Printf("orch: children of %s: %v", parent, err)
	}
	for _, k := range kids {
		e.dispatch(Command{Kind: CmdSessionClose, Session: k.ID})
	}
}

// prompted is the text of the prompt pocketd sent a session that started the turn that began; a turn the agent starts
// on its own, as on a background task's notice, has none. A wake counts: it is how a child hears that its own children
// finished, and its turn may give the report it held back for them. So does a bot's message (RefFollowUp). A prompt sent to an idle agent waits, running, for
// its turn and then says it started one; pocketd may send it before the sink records the turn before as ended. Without
// that word, as from a host, only a prompt sent after that end and not turnless counts.
const prompted = `SELECT json_extract(payload, '$.text') FROM outbox WHERE session_id = ?1 AND kind = '` + EffTurnStart + `'
	AND (json_extract(payload, '$.origin') IN ('` + OriginUser + `', '` + OriginWake + `')
		OR EXISTS (SELECT 1 FROM json_each(payload, '$.refs') WHERE value = '` + RefFollowUp + `'))
	AND created_at <= (SELECT started_at FROM turns WHERE id = ?2)
	AND CASE
		WHEN state = 'running' THEN 1
		WHEN state != 'done' THEN 0
		WHEN json_extract(result, '$.started') THEN created_at > COALESCE((SELECT MAX(started_at) FROM turns WHERE session_id = ?1 AND id < ?2), 0)
		ELSE COALESCE(json_extract(result, '$.turnless'), 0) = 0
			AND created_at >= COALESCE((SELECT MAX(ended_at) FROM turns WHERE session_id = ?1 AND id < ?2), 0)
	END
	ORDER BY id DESC LIMIT 1`

func (e *Engine) followUp(child string, turn int64) {
	var brief string
	if e.store.db.QueryRow(prompted, child, turn).Scan(&brief) != nil {
		return
	}
	// The owner's message to a Home chat after it answered a hand-off is the owner's, no follow-up of the task.
	ts, err := e.store.Delegations(`child_id = ? AND isolation != '`+IsolationHome+`' ORDER BY created_at DESC, rowid DESC LIMIT 1`, child)
	if err != nil || len(ts) == 0 || !ts[0].Terminal() {
		return
	}
	e.dispatch(NewCommand(fmt.Sprintf("follow_%s_%d", child, turn), CmdDelegateFollow, ts[0].ParentID, TaskPayload{TaskID: ts[0].TaskID, Brief: brief}))
}

func (e *Engine) settleChild(c TurnChange) {
	if c.Restarted {
		return
	}
	if e.settleHandoffs(c) {
		return
	}
	ts, err := e.store.Delegations(`child_id = ? AND isolation != '`+IsolationHome+`' AND status IN ('starting', 'working') ORDER BY created_at DESC LIMIT 1`, c.Session)
	if err != nil {
		return
	}
	if len(ts) == 0 {
		e.followUpThere(c)
		return
	}
	t := ts[0]
	p := TaskPayload{TaskID: t.TaskID, Status: TaskCompleted}
	switch {
	case c.To == "closed":
		p.Status, p.Error = TaskCancelled, "The session was closed"
	case c.Stopped:
		p.Status, p.Summary, p.Stopped = TaskCancelled, "Stopped by the user", true
		e.settleTask(t, p)
		return
	case c.Failed:
		p.Status, p.Error = TaskFailed, c.Error
	}
	if c.To == "closed" || c.Failed {
		p.Summary = e.store.LatestReply(c.Session)
		e.settleTask(t, p)
		return
	}
	// OnTurn runs on the sink's writer, which the reply still has to pass through.
	e.running.Add(1)
	go func() {
		defer e.running.Done()
		// The child can go idle before its interrupted result reaches the timeline.
		resultError := e.awaitTurnEnd(c.Session, c.Turn)
		p.Summary, p.Turn = e.store.reply(c.Session, c.Turn), c.Turn
		if resultError != "" && e.store.IsHome(t.ParentID) {
			p.Status, p.Error = TaskFailed, resultError
			if resultError == "interrupted" {
				p.Status = TaskCancelled
			}
		}
		if e.PR != nil && t.Isolation == "worktree" && t.Environment == "" {
			p.PR = e.PR(c.Session)
		}
		e.settleTask(t, p)
	}()
}

func (e *Engine) settleTask(t Delegation, p TaskPayload) {
	if e.Diff != nil && t.Isolation == "worktree" && t.Environment == "" {
		p.Diff = e.Diff(t.ChildID)
	}
	if e.FinishTask != nil {
		branch, err := e.FinishTask(e.ctx, t)
		p.ResultBranch = branch
		if err != nil {
			p.Status, p.Error = TaskFailed, err.Error()
		}
	}
	e.dispatch(NewCommand("", CmdDelegateSettle, t.ParentID, p))
}

// handedIn are the tasks of the hand-off whose turn started turn in session: the turn start pocketd sent it with
// origin handoff, after the turn before began and before this one did. None for a turn anything else started.
const handedIn = `SELECT COALESCE(json_extract(payload, '$.refs'), '[]') FROM outbox WHERE session_id = ?1 AND kind = '` + EffTurnStart + `'
	AND json_extract(payload, '$.origin') = '` + OriginHandoff + `'
	AND CASE WHEN state = 'running' THEN 1 WHEN state = 'done' AND json_valid(result) THEN COALESCE(json_extract(result, '$.started'), 0) ELSE 0 END
	AND created_at <= (SELECT started_at FROM turns WHERE id = ?2)
	AND created_at > COALESCE((SELECT MAX(started_at) FROM turns WHERE session_id = ?1 AND id < ?2), 0)
	ORDER BY id DESC LIMIT 1`

func handoffTasks(q querier, session string, turn int64) []string {
	var refs string
	if turn == 0 || q.QueryRow(handedIn, session, turn).Scan(&refs) != nil {
		return nil
	}
	var ids []string
	json.Unmarshal([]byte(refs), &ids)
	return ids
}

// handedDepth is the depth of the hand-off whose turn session is in now; 0 when its latest turn is no hand-off's.
func handedDepth(q querier, session string) (int, error) {
	var turn int64
	if err := q.QueryRow(`SELECT COALESCE(MAX(id), 0) FROM turns WHERE session_id = ?`, session).Scan(&turn); err != nil {
		return 0, err
	}
	ids := handoffTasks(q, session, turn)
	if len(ids) == 0 {
		return 0, nil
	}
	ts, err := loadDelegations(q, `task_id = ?`, ids[0])
	if err != nil || len(ts) == 0 {
		return 0, err
	}
	return ts[0].Depth, nil
}

// settleHandoffs settles the hand-offs a Home chat's ended turn was for, with that turn's reply, and on the chat's
// close every hand-off it had not answered. Any other turn of a Home chat (its owner's) settles none. It says whether
// the turn was a hand-off's, so no other task settles by it.
func (e *Engine) settleHandoffs(c TurnChange) bool {
	if c.To == "closed" {
		ts, err := e.store.Delegations(`child_id = ? AND isolation = '`+IsolationHome+`' AND status IN ('starting', 'working')`, c.Session)
		if err != nil {
			log.Printf("orch: hand-offs of %s: %v", c.Session, err)
		}
		for _, t := range ts {
			e.dispatch(NewCommand("", CmdDelegateSettle, t.ParentID, TaskPayload{TaskID: t.TaskID, Status: TaskFailed, Error: "The bot's chat closed before it answered this hand-off; hand it again"}))
		}
		return false
	}
	if strings.Contains(c.Session, "/") {
		return e.settleHandoffsThere(c)
	}
	ids := handoffTasks(e.store.db, c.Session, c.Turn)
	if len(ids) == 0 {
		return false
	}
	var ts []Delegation
	for _, id := range ids {
		t, err := e.store.Delegations(`task_id = ? AND isolation = '`+IsolationHome+`' AND status IN ('starting', 'working')`, id)
		if err == nil {
			ts = append(ts, t...)
		}
	}
	if c.Stopped || c.Failed {
		for _, t := range ts {
			e.settleHandoff(c, t, e.store.reply(c.Session, c.Turn))
		}
		return true
	}
	// OnTurn runs on the sink's writer, which the reply still has to pass through.
	e.running.Add(1)
	go func() {
		defer e.running.Done()
		e.awaitTurnEnd(c.Session, c.Turn)
		for _, t := range ts {
			e.settleHandoff(c, t, e.handoffReply(c, t))
		}
	}()
	return true
}

// handoffReply is what the turn that answered hand-off t said last. As on a host, that turn is the one whose message
// names the task: counting results fails when the result of the turn before reaches the timeline after this turn
// began, and the reply would be that turn's. Without the message in turnEndWait, it is c's turn's.
func (e *Engine) handoffReply(c TurnChange, t Delegation) string {
	deadline := time.Now().Add(turnEndWait)
	for {
		var reply string
		if e.store.db.QueryRow(answeredThere, c.Session, t.TaskID).Scan(&reply) == nil {
			return reply
		}
		if time.Now().After(deadline) {
			return e.store.reply(c.Session, c.Turn)
		}
		select {
		case <-e.ctx.Done():
			return ""
		case <-time.After(50 * time.Millisecond):
		}
	}
}

// settleHandoff settles t with the turn of its Home chat, now ended, that was for it.
func (e *Engine) settleHandoff(c TurnChange, t Delegation, reply string) {
	p := TaskPayload{TaskID: t.TaskID, Status: TaskCompleted, Summary: reply}
	switch {
	case c.Stopped:
		p.Status, p.Summary, p.Stopped = TaskCancelled, "Stopped by the user", true
	case c.Failed:
		p.Status, p.Error = TaskFailed, c.Error
	}
	// No turn is named: the Home chat's next turn, queued or not, is its owner's or another hand-off's.
	e.dispatch(NewCommand("", CmdDelegateSettle, t.ParentID, p))
}

// answeredThere is the reply to the hand-off of a task in a linked host's Home chat: what its turn there said last. A
// host takes a prompt without saying which turn it starts, so the turn is the one whose message names the task
// (HandoffText). No row until that turn's result is in.
const answeredThere = `WITH asked AS (SELECT MAX(seq) AS seq FROM items WHERE session_id = ?1 AND kind = 'user' AND parent_tool = '' AND instr(text, '(task ' || ?2 || '):') > 0),
	ended AS (SELECT MIN(i.seq) AS seq FROM items i, asked WHERE i.session_id = ?1 AND i.kind = 'result' AND i.parent_tool = '' AND i.seq > asked.seq)
	SELECT COALESCE((SELECT text FROM items WHERE session_id = ?1 AND kind = 'assistant' AND parent_tool = '' AND seq > asked.seq AND seq < ended.seq ORDER BY seq DESC LIMIT 1), '')
	FROM asked, ended WHERE ended.seq IS NOT NULL`

// settleHandoffsThere is settleHandoffs for a turn of a Home chat on a linked host: it settles each hand-off answered
// there by now.
func (e *Engine) settleHandoffsThere(c TurnChange) bool {
	ts, err := e.store.Delegations(`child_id = ? AND isolation = '`+IsolationHome+`' AND status IN ('starting', 'working')`, c.Session)
	if err != nil || len(ts) == 0 {
		return false
	}
	e.running.Add(1)
	go func() {
		defer e.running.Done()
		e.awaitTurnEnd(c.Session, c.Turn)
		for _, t := range ts {
			var reply string
			if e.store.db.QueryRow(answeredThere, c.Session, t.TaskID).Scan(&reply) == nil {
				e.settleHandoff(c, t, reply)
			}
		}
	}()
	return true
}

// promptedThere is the text of a prompt or wake in the timeline of a session's turn: a host takes a prompt sent to it
// straight, so none from here marks the start of its child's turn.
const promptedThere = `SELECT text FROM items WHERE session_id = ?1 AND kind = 'user' AND parent_tool = ''
	AND COALESCE(json_extract(body, '$.origin'), '') IN ('', '` + OriginWake + `')
	AND seq > COALESCE((SELECT seq FROM items WHERE session_id = ?1 AND kind = 'result' AND parent_tool = '' ORDER BY seq
		LIMIT 1 OFFSET (SELECT results_before FROM turns WHERE id = ?2) - 1), 0)
	ORDER BY seq LIMIT 1`

// followUpThere opens a follow-up for a host's settled child whose turn, now ended, a prompt on the host started, and
// settles it with that turn.
func (e *Engine) followUpThere(c TurnChange) {
	if c.To == "closed" || c.Turn == 0 {
		return
	}
	ts, err := e.store.Delegations(`child_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1`, c.Session)
	if err != nil || len(ts) == 0 || !ts[0].Terminal() || ts[0].Environment == "" {
		return
	}
	e.running.Add(1)
	go func() {
		defer e.running.Done()
		e.awaitTurnEnd(c.Session, c.Turn)
		var brief string
		if e.store.db.QueryRow(promptedThere, c.Session, c.Turn).Scan(&brief) != nil {
			return
		}
		if _, err := e.Dispatch(NewCommand(fmt.Sprintf("follow_%s_%d", c.Session, c.Turn), CmdDelegateFollow, ts[0].ParentID, TaskPayload{TaskID: ts[0].TaskID, Brief: brief})); err == nil {
			e.settleChild(c)
		}
	}()
}

// catchUp settles a child whose turn ended before its task recorded it: the
// launcher prompts the child before it returns the child's id.
func (e *Engine) catchUp(child string) {
	var state, msg, status string
	err := e.store.db.QueryRow(`SELECT t.state, t.error, s.status FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.session_id = ? AND t.ended_at > 0 ORDER BY t.id DESC LIMIT 1`, child).Scan(&state, &msg, &status)
	if err != nil || status == "working" || status == "needsYou" {
		return
	}
	e.settleChild(TurnChange{Session: child, From: "working", To: status, Failed: state == "failed", Stopped: state == "interrupted", Error: msg})
}

// FailOrphans fails each working task whose child isn't running: a cold
// restart ended its turn and no restore brought it back, so nothing else will
// settle it. It runs once the restore has listed every agent it brings back.
func (e *Engine) FailOrphans() {
	if e.Live == nil {
		return
	}
	// A host's child runs on there; its mirror settles it once the link is back.
	ts, err := e.store.Delegations(`status = 'working' AND child_id != '' AND environment_id = ''`)
	if err != nil {
		log.Printf("orch: orphans: %v", err)
		return
	}
	for _, t := range ts {
		if _, ok := e.Live(t.ChildID); !ok {
			e.dispatch(NewCommand("", CmdDelegateSettle, t.ParentID, TaskPayload{TaskID: t.TaskID, Status: TaskFailed, Error: "pocketd restarted during the turn"}))
		}
	}
}

// FailHost fails each unsettled task on host, which was removed, so nothing will settle them; name is how the
// task's error names it.
func (e *Engine) FailHost(host, name string) {
	ts, err := e.store.Delegations(`status IN ('queued', 'starting', 'working') AND environment_id = ?`, host)
	if err != nil {
		log.Printf("orch: tasks on %s: %v", host, err)
		return
	}
	for _, t := range ts {
		e.dispatch(NewCommand("", CmdDelegateSettle, t.ParentID, TaskPayload{TaskID: t.TaskID, Status: TaskFailed, Error: "The host " + name + " was removed"}))
	}
	e.pumpOthers("")
}

// Relink sends again each of host's sessions' stop that failed, as one does while the link is down: a task cancelled
// then would run on there. Only a session's last effect is sent again, so a stop older than a prompt stays undone.
func (e *Engine) Relink(host string) {
	_, err := e.store.db.Exec(`UPDATE outbox SET state = 'pending' WHERE state = 'failed' AND kind IN (?, ?)
		AND id IN (SELECT MAX(id) FROM outbox WHERE session_id LIKE ? GROUP BY session_id)`, EffInterrupt, EffClose, host+"/%")
	if err != nil {
		log.Printf("orch: stops on %s: %v", host, err)
		return
	}
	e.KickAll()
}

// pumpOthers lets every other chat with a queued task use the room a settled
// task left under the per-Mac limit, oldest queue first.
func (e *Engine) pumpOthers(parent string) {
	rows, err := e.store.db.Query(`SELECT parent_id FROM delegations WHERE status = 'queued' AND parent_id != ? GROUP BY parent_id ORDER BY MIN(created_at)`, parent)
	if err != nil {
		return
	}
	var parents []string
	for rows.Next() {
		var p string
		rows.Scan(&p)
		parents = append(parents, p)
	}
	rows.Close()
	for _, p := range parents {
		e.dispatch(Command{Kind: CmdDelegatePump, Session: p})
	}
}

// turnEndWait bounds how long a settle waits for the turn's reply to reach the timeline.
const turnEndWait = 3 * time.Second

// awaitTurnEnd waits, up to turnEndWait, for the session's turn (0 for its last) to reach its
// timeline: a turn ends on the agent's stream, and its reply comes through
// the transcript after.
func (e *Engine) awaitTurnEnd(session string, turn int64) string {
	_, before := e.store.turn(session, turn)
	deadline := time.Now().Add(turnEndWait)
	for time.Now().Before(deadline) {
		var result string
		if e.store.db.QueryRow(`SELECT COALESCE(json_extract(body, '$.error'), '') FROM items
			WHERE session_id = ? AND kind = 'result' AND parent_tool = '' ORDER BY seq LIMIT 1 OFFSET ?`, session, before).Scan(&result) == nil {
			return result
		}
		select {
		case <-e.ctx.Done():
			return ""
		case <-time.After(50 * time.Millisecond):
		}
	}
	return ""
}

// turn is the session's turn id (0 for its last) and how many results its timeline held as that turn began.
func (s *Store) turn(session string, turn int64) (id int64, before int) {
	s.db.QueryRow(`SELECT id, results_before FROM turns WHERE session_id = ?1 AND ?2 IN (0, id) ORDER BY id DESC LIMIT 1`, session, turn).Scan(&id, &before)
	return id, before
}

// LatestReply is the newest assistant text outside sub-agents of the session's latest turn.
func (s *Store) LatestReply(session string) string { return s.reply(session, 0) }

// reply is the newest assistant text outside sub-agents of the session's turn (0 for its last): after the result that
// ended the turn before it, and up to the one that ended it.
func (s *Store) reply(session string, turn int64) string {
	id, before := s.turn(session, turn)
	result := func(n int) (seq int64, ok bool) {
		err := s.db.QueryRow(`SELECT seq FROM items WHERE session_id = ? AND kind = 'result' AND parent_tool = '' ORDER BY seq LIMIT 1 OFFSET ?`, session, n-1).Scan(&seq)
		return seq, err == nil
	}
	var after, until int64 = 0, math.MaxInt64
	if before > 0 {
		after, _ = result(before)
	}
	var next int
	if s.db.QueryRow(`SELECT results_before FROM turns WHERE session_id = ? AND id > ? ORDER BY id LIMIT 1`, session, id).Scan(&next) == nil {
		// The next turn may begin before this one's result is in.
		if seq, ok := result(max(next, before+1)); ok {
			until = seq
		}
	}
	var text string
	s.db.QueryRow(`SELECT text FROM items WHERE session_id = ? AND kind = 'assistant' AND parent_tool = '' AND seq > ? AND seq < ? ORDER BY seq DESC LIMIT 1`, session, after, until).Scan(&text)
	return text
}

func (e *Engine) dispatch(cmd Command) {
	if _, err := e.Dispatch(cmd); err != nil {
		log.Printf("orch: %s for %s: %v", cmd.Kind, cmd.Session, err)
	}
}

// AskOpened records a question or permission ask; a child's question reaches its parent.
func (e *Engine) AskOpened(session, requestID, kind string, payload json.RawMessage) {
	e.dispatch(NewCommand("", CmdRequestOpen, session, RequestPayload{RequestID: requestID, Kind: kind, Payload: payload}))
}

// AskClosed records an ask answered or gone, and drops the parent's notice of it.
func (e *Engine) AskClosed(session, requestID, answer string, choices map[string]string) {
	e.dispatch(NewCommand("", CmdRequestClose, session, RequestPayload{RequestID: requestID, Decision: answer, Answers: choices}))
}

// Lineage is what the store kept of where session id came from.
func (s *Store) Lineage(id string) agent.Lineage {
	x, err := s.Session(id)
	if err != nil || x == nil {
		return agent.Lineage{}
	}
	l := agent.Lineage{Parent: x.ParentID, Relationship: x.Relationship, CreatedBy: x.CreatedBy, Title: x.Title}
	if ts, err := s.Delegations(`child_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1`, id); err == nil && len(ts) == 1 {
		l.Delegation = &proto.DelegationRef{TaskID: ts[0].TaskID, Status: ts[0].Status, WorkState: ts[0].WorkState}
	}
	return l
}
