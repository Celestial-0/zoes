package orch

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// Goal is one request an owner made of a bot, followed across every worker and hand-off it takes. Its tasks name it
// (Delegation.Goal); it ends done only once its criteria hold, or closed by the owner.
type Goal struct {
	ID       string      `json:"id"`
	Session  string      `json:"session"` // the chat that opened it
	Owner    string      `json:"owner"`   // the bot that answers for it, by id; "" for a session that is no bot
	Text     string      `json:"text"`
	Criteria []Criterion `json:"criteria"`
	Retries  int         `json:"retries"` // corrective attempts the owner allows; 0 = none
	Attempts []Attempt   `json:"attempts"`
	Blocker  string      `json:"blocker,omitempty"`  // what it waits on
	NeedsYou string      `json:"needsYou,omitempty"` // the decision only the owner can make
	Next     string      `json:"next,omitempty"`
	State    string      `json:"state"`
	// Edits counts the worker runs of the goal that changed a branch: a check recorded before the last is stale.
	Edits     int         `json:"edits,omitempty"`
	History   []GoalEvent `json:"history"`
	CreatedAt int64       `json:"createdAt"`
	UpdatedAt int64       `json:"updatedAt"`
}

const (
	GoalOpen   = "open"
	GoalDone   = "done"
	GoalClosed = "closed"
)

// Criterion is one outcome the goal must reach. Verify says only a check the bot ran meets it, never a worker's word.
type Criterion struct {
	ID     string  `json:"id"`
	Text   string  `json:"text"`
	Verify bool    `json:"verify,omitempty"`
	Checks []Check `json:"checks,omitempty"` // oldest first; the last is the one that counts
}

// Check is one result against a criterion.
type Check struct {
	Status   string `json:"status"` // passed, failed or unverified
	How      string `json:"how,omitempty"`
	Evidence string `json:"evidence,omitempty"` // command output, a test report or a link
	Revision string `json:"revision,omitempty"` // the commit checked
	Reason   string `json:"reason,omitempty"`   // why it could not be checked
	Next     string `json:"next,omitempty"`     // what would check it
	Claim    bool   `json:"claim,omitempty"`    // a worker said so; nobody ran it
	Task     string `json:"task,omitempty"`     // the worker's result it checked, which a retry goes back to
	Edits    int    `json:"edits,omitempty"`    // the goal's Edits when it was recorded
	At       int64  `json:"at"`
}

const (
	CheckPassed     = "passed"
	CheckFailed     = "failed"
	CheckUnverified = "unverified"
)

// Attempt is a corrective run sent back to a worker for a failed criterion.
type Attempt struct {
	Task      string `json:"task"` // the task whose result failed
	Criterion string `json:"criterion"`
	At        int64  `json:"at"`
}

type GoalEvent struct {
	At   int64  `json:"at"`
	Text string `json:"text"`
	// From, To and Task are a hand-off's bots and task, so one that fails gives the goal back; Undid is the task of the
	// hand-off a give-back undid.
	From  string   `json:"from,omitempty"`
	To    string   `json:"to,omitempty"`
	Task  string   `json:"task,omitempty"`
	Undid []string `json:"undid,omitempty"`
}

// GoalPayload is every goal command's. Owner marks the owner's own command from a client, which alone closes a goal.
type GoalPayload struct {
	GoalID    string          `json:"goalId,omitempty"`
	Text      string          `json:"text,omitempty"`
	Criteria  []CriterionSpec `json:"criteria,omitempty"`
	Retries   int             `json:"retries,omitempty"`
	Criterion string          `json:"criterion,omitempty"`
	Check     Check           `json:"check,omitzero"`
	TaskID    string          `json:"taskId,omitempty"`
	Expected  string          `json:"expected,omitempty"`
	Blocker   *string         `json:"blocker,omitempty"`
	NeedsYou  *string         `json:"needsYou,omitempty"`
	Next      *string         `json:"next,omitempty"`
	State     string          `json:"state,omitempty"`
	Owner     bool            `json:"owner,omitempty"`
}

type CriterionSpec struct {
	Text   string `json:"text"`
	Verify bool   `json:"verify,omitempty"`
}

// Fresh is c's last check when no edit came after it.
func (g Goal) Fresh(c Criterion) (Check, bool) {
	if len(c.Checks) == 0 {
		return Check{}, false
	}
	k := c.Checks[len(c.Checks)-1]
	return k, k.Edits >= g.Edits
}

// Met says c holds: its fresh check passed, and was run, not claimed, when c needs verifying.
func (g Goal) Met(c Criterion) bool {
	k, fresh := g.Fresh(c)
	return fresh && k.Status == CheckPassed && (!c.Verify || !k.Claim)
}

// Unmet are the criteria that don't hold yet, by text.
func (g Goal) Unmet() []string {
	var out []string
	for _, c := range g.Criteria {
		if !g.Met(c) {
			out = append(out, c.Text)
		}
	}
	return out
}

func (g Goal) criterion(id string) int {
	return slices.IndexFunc(g.Criteria, func(c Criterion) bool { return c.ID == id })
}

// mayAct says whether the command's caller answers for g: its bot owns it, or it is the chat that opened it.
func (g Goal) mayAct(st State, cmd Command) bool {
	if g.Owner != "" {
		return st.Hop.Caller != nil && st.Hop.Caller.BotID == g.Owner
	}
	return cmd.Session == g.Session
}

func goalCommand(st State, cmd Command, p GoalPayload, ids *idSeq) (Decision, error) {
	if st.Hop.Caller != nil && st.Hop.Caller.Kind == botstore.KindWorker {
		return Decision{}, refuse(CodeForbidden, "A worker reports to its bot; only the bot records checks and changes its goal")
	}
	if cmd.Kind == CmdGoalOpen {
		return goalOpen(st, cmd, p, ids)
	}
	if st.Goal == nil {
		return Decision{}, refuse(CodeNotFound, "Unknown goal "+p.GoalID)
	}
	g := *st.Goal
	g.Criteria = slices.Clone(g.Criteria)
	if !p.Owner && !g.mayAct(st, cmd) {
		return Decision{}, refuse(CodeForbidden, "Only the bot that answers for this goal changes it")
	}
	if g.State != GoalOpen && !(cmd.Kind == CmdGoalUpdate && p.Owner && p.State == GoalOpen) {
		return Decision{}, refuse(CodeConflict, "This goal is "+g.State)
	}
	var d Decision
	var err error
	switch cmd.Kind {
	case CmdGoalCheck:
		err = goalCheck(&g, st, p)
	case CmdGoalRetry:
		d, err = goalRetry(&g, st, cmd, p)
	case CmdGoalUpdate:
		err = goalUpdate(&g, st, cmd, p)
	default:
		err = refuse(CodeInvalid, "Unknown command "+cmd.Kind)
	}
	if err != nil {
		return Decision{}, err
	}
	g.UpdatedAt = st.Now
	d.Goals = []Goal{g}
	d.Delegations = append(d.Delegations, st.GoalTasks...)
	d.Result = g
	return d, nil
}

func goalOpen(st State, cmd Command, p GoalPayload, ids *idSeq) (Decision, error) {
	if st.Session == nil {
		return Decision{}, refuse(CodeNotFound, "Unknown session "+cmd.Session)
	}
	text := strings.TrimSpace(p.Text)
	if text == "" {
		return Decision{}, refuse(CodeInvalid, "A goal needs its text: what the owner asked for, in their words")
	}
	if p.Retries < 0 || p.Retries > MaxRetries {
		return Decision{}, refuse(CodeInvalid, fmt.Sprintf("retries is 0 to %d", MaxRetries))
	}
	g := Goal{ID: ids.next("goal"), Session: cmd.Session, Text: text, Retries: p.Retries, State: GoalOpen, CreatedAt: st.Now, UpdatedAt: st.Now}
	if st.Hop.Caller != nil {
		g.Owner = st.Hop.Caller.BotID
	}
	for i, c := range p.Criteria {
		if strings.TrimSpace(c.Text) == "" {
			return Decision{}, refuse(CodeInvalid, "A criterion can't be empty")
		}
		g.Criteria = append(g.Criteria, Criterion{ID: fmt.Sprintf("c%d", i+1), Text: strings.TrimSpace(c.Text), Verify: c.Verify})
	}
	return Decision{Goals: []Goal{g}, Result: g}, nil
}

// MaxRetries caps the corrective attempts an owner can allow one goal.
const MaxRetries = 3

func goalCheck(g *Goal, st State, p GoalPayload) error {
	i := g.criterion(p.Criterion)
	if i < 0 {
		return refuse(CodeNotFound, "Unknown criterion "+p.Criterion)
	}
	k := p.Check
	switch {
	case k.Status != CheckPassed && k.Status != CheckFailed && k.Status != CheckUnverified:
		return refuse(CodeInvalid, "status is passed, failed or unverified")
	case k.Status == CheckUnverified && (strings.TrimSpace(k.Reason) == "" || strings.TrimSpace(k.Next) == ""):
		return refuse(CodeInvalid, "An unverified result says why (reason) and what would check it (next)")
	case k.Status != CheckUnverified && !k.Claim && (strings.TrimSpace(k.How) == "" || strings.TrimSpace(k.Evidence) == "" || strings.TrimSpace(k.Revision) == ""):
		return refuse(CodeInvalid, "A result you recorded says what you checked (how), what you saw (evidence) and the commit you checked (revision)")
	}
	k.At, k.Edits, k.Task = st.Now, g.Edits, p.TaskID
	c := g.Criteria[i]
	c.Checks = append(slices.Clone(c.Checks), k)
	g.Criteria[i] = c
	return nil
}

func goalRetry(g *Goal, st State, cmd Command, p GoalPayload) (Decision, error) {
	i := g.criterion(p.Criterion)
	if i < 0 {
		return Decision{}, refuse(CodeNotFound, "Unknown criterion "+p.Criterion)
	}
	c := g.Criteria[i]
	if slices.ContainsFunc(g.Attempts, func(a Attempt) bool { return a.Task == p.TaskID && a.Criterion == c.ID }) {
		// The same failed result again: its attempt is already on its way.
		return Decision{}, nil
	}
	t := st.Task
	k, fresh := g.Fresh(c)
	switch {
	case st.Asleep:
		return Decision{}, refuse(CodeConflict, "Your owner paused you: no corrective attempt starts")
	case g.Retries == 0:
		return Decision{}, refuse(CodeForbidden, "Retries are off for this goal: report the failure to the owner")
	case len(g.Attempts) >= g.Retries:
		return Decision{}, refuse(CodeConflict, fmt.Sprintf("This goal used its %d retries: tell the owner what still fails and what it needs from them", g.Retries))
	case t == nil || t.Goal != g.ID:
		return Decision{}, refuse(CodeNotFound, "Task "+p.TaskID+" is no task of this goal")
	case t.Home() || t.ChildID == "":
		return Decision{}, refuse(CodeInvalid, "Only a worker's own result goes back to it")
	case t.ParentID != cmd.Session:
		return Decision{}, refuse(CodeForbidden, "Only the session that started this worker sends it back to work")
	case st.Worker == nil || st.Worker.ClosedAt > 0 || st.Worker.Status == "closed":
		return Decision{}, refuse(CodeConflict, "That worker's chat is closed: start a new worker for this criterion")
	case t.Status != TaskCompleted:
		return Decision{}, refuse(CodeConflict, "Task "+t.TaskID+" is "+t.Status+": only a completed worker's result goes back to it")
	case slices.ContainsFunc(st.GoalTasks, func(x Delegation) bool { return x.ChildID == t.ChildID && x.CreatedAt > t.CreatedAt && x.Terminal() }):
		return Decision{}, refuse(CodeConflict, "That worker has a newer result; retry against it")
	case !fresh || k.Status != CheckFailed || k.Claim:
		return Decision{}, refuse(CodeConflict, "Record the failed check first (goal_check): only a result you saw fail goes back to the worker; one you couldn't check goes to the owner")
	case k.Task != t.TaskID:
		return Decision{}, refuse(CodeConflict, "That failure was recorded against another result: record this worker's check with its taskId first")
	}
	g.Attempts = append(slices.Clone(g.Attempts), Attempt{Task: t.TaskID, Criterion: c.ID, At: st.Now})
	text := RetryBrief(*g, c, k, p.Expected, len(g.Attempts))
	send := NewCommand("retry_"+t.TaskID+"_"+c.ID, CmdMessageSend, t.ChildID, SendPayload{Text: text, Origin: OriginContext, Refs: []string{RefFollowUp}})
	return Decision{Follow: []Command{send}}, nil
}

// RetryBrief is what a corrective attempt tells the worker: the goal, the criterion it missed, and what was seen.
func RetryBrief(g Goal, c Criterion, k Check, expected string, n int) string {
	var b strings.Builder
	fmt.Fprintf(&b, "Corrective attempt %d of %d. The goal: %s\n\nThis criterion failed: %s\n", n, g.Retries, g.Text, c.Text)
	if expected = strings.TrimSpace(expected); expected != "" {
		fmt.Fprintf(&b, "Expected: %s\n", expected)
	}
	fmt.Fprintf(&b, "Checked: %s\nObserved: %s\n", k.How, k.Evidence)
	if k.Revision != "" {
		fmt.Fprintf(&b, "At revision: %s\n", k.Revision)
	}
	b.WriteString("\nFix the cause in your worktree and push to the same branch. Edits unrelated to this criterion, and skipping, deleting or weakening a test, don't count as a fix. Your report says what you changed and how you checked it.")
	return b.String()
}

func goalUpdate(g *Goal, st State, cmd Command, p GoalPayload) error {
	if p.Blocker != nil {
		g.Blocker = strings.TrimSpace(*p.Blocker)
	}
	if p.NeedsYou != nil {
		g.NeedsYou = strings.TrimSpace(*p.NeedsYou)
	}
	if p.Next != nil {
		g.Next = strings.TrimSpace(*p.Next)
	}
	switch p.State {
	case "":
	case GoalDone:
		// The hand-off the caller works in settles only when its turn ends; one still queued behind it doesn't count.
		inside := func(t Delegation) bool {
			return t.Home() && t.ChildID == cmd.Session && !handoffQueued(st.Queue, t.TaskID)
		}
		if open := slices.IndexFunc(st.GoalTasks, func(t Delegation) bool { return !t.Terminal() && !inside(t) }); open >= 0 {
			return refuse(CodeConflict, fmt.Sprintf("%q hasn't settled: the goal stays open until its work does", st.GoalTasks[open].Title))
		}
		if pendingAttempt(*g, st.GoalTasks) {
			return refuse(CodeConflict, "A corrective attempt hasn't started yet: the goal stays open until it reports")
		}
		if unmet := g.Unmet(); len(unmet) > 0 {
			return refuse(CodeConflict, "These criteria don't hold yet: "+strings.Join(unmet, "; ")+". Check them (goal_check), or tell the owner what stays open; only the owner closes a goal that falls short")
		}
		g.State, g.Blocker, g.NeedsYou, g.Next = GoalDone, "", "", ""
	case GoalClosed, GoalOpen:
		if !p.Owner {
			return refuse(CodeForbidden, "Only the owner closes or reopens a goal")
		}
		g.State = p.State
		g.History = append(slices.Clone(g.History), GoalEvent{At: st.Now, Text: map[string]string{GoalClosed: "Closed by the owner", GoalOpen: "Reopened by the owner"}[p.State]})
	default:
		return refuse(CodeInvalid, "state is done, or closed by the owner")
	}
	return nil
}

// linkGoal ties a delegate's task to its goal: a worker joins it, and an accepted hand-off makes the bot it goes to
// the one that answers for it, in the same write, so a refused hand-off leaves the owner as it was.
func linkGoal(st State, cmd Command, t *Delegation, d *Decision) error {
	if st.Goal == nil {
		return refuse(CodeNotFound, "Unknown goal "+t.Goal)
	}
	g := *st.Goal
	if !g.mayAct(st, cmd) {
		return refuse(CodeForbidden, "Only the bot that answers for this goal hands its work on")
	}
	if g.State != GoalOpen {
		return refuse(CodeConflict, "This goal is "+g.State)
	}
	if t.BotID != "" && st.Hop.Away {
		return refuse(CodeConflict, "A goal stays on this computer: hand the work to a bot here, or hand it on without the goal")
	}
	if t.BotID != "" {
		g.History = append(slices.Clone(g.History), GoalEvent{At: st.Now, Text: fmt.Sprintf("Handed from %s to %s", g.Owner, t.BotID), From: g.Owner, To: t.BotID, Task: t.TaskID})
		g.Owner, g.Blocker, g.NeedsYou = t.BotID, "", ""
		t.Brief += "\n\n" + GoalText(g)
		resend(st, *t, d)
	}
	g.UpdatedAt = st.Now
	d.Goals = append(d.Goals, g)
	return nil
}

// GoalText is the goal as a bot reads it: its text, each criterion with where it stands, and the retries left.
func GoalText(g Goal) string {
	var b strings.Builder
	fmt.Fprintf(&b, "Goal %s: %s\n", g.ID, g.Text)
	for _, c := range g.Criteria {
		state := "not checked"
		if k, fresh := g.Fresh(c); len(c.Checks) > 0 {
			state = k.Status
			if k.Claim {
				state += " (worker's claim)"
			}
			if !fresh {
				state += " (stale: edited since)"
			}
		}
		verify := ""
		if c.Verify {
			verify = ", must be verified"
		}
		fmt.Fprintf(&b, "- %s %s%s: %s\n", c.ID, c.Text, verify, state)
	}
	fmt.Fprintf(&b, "Retries: %d of %d used.", len(g.Attempts), g.Retries)
	return b.String()
}

// goalSettled follows a task of the goal settling: a failed or cancelled hand-off gives the goal back to the bot that
// handed it, and a worker that changed its branch makes earlier checks stale.
func goalSettled(st State, t Delegation, status string, d *Decision) {
	if st.Goal == nil || t.Goal != st.Goal.ID {
		return
	}
	if t.Home() && status != TaskCompleted {
		returned(st, t, d)
		return
	}
	edited(st, t, status, d)
}

func returned(st State, t Delegation, d *Decision) {
	g := *st.Goal
	// Only the hand-off that gives the owner the goal now gives it back: the latest one no give-back undid.
	undone := map[string]bool{}
	for _, e := range g.History {
		for _, id := range e.Undid {
			undone[id] = true
		}
	}
	for i, e := range slices.Backward(g.History) {
		if e.Task == "" || undone[e.Task] {
			continue
		}
		if e.Task != t.TaskID || e.To != g.Owner {
			return
		}
		back, skipped := handedBack(st, g.History[:i], undone, e)
		g.History = append(slices.Clone(g.History), GoalEvent{At: st.Now, Text: fmt.Sprintf("The hand-off to %s ended without it; back with %s", t.BotID, back), Undid: append(skipped, t.TaskID)})
		g.Owner, g.UpdatedAt = back, st.Now
		// Done inside a hand-off that then failed is not done: the bot it goes back to carries on.
		if g.State == GoalDone {
			g.State = GoalOpen
		}
		d.Goals = append(d.Goals, g)
		resend(st, t, d)
		return
	}
}

// handedBack is who gets the goal when hand-off e fails: the bot that handed it, unless that bot's own hand-off has
// since failed or been cancelled while a later one held the goal, and so on up the chain. skipped are those hand-offs.
func handedBack(st State, before []GoalEvent, undone map[string]bool, e GoalEvent) (back string, skipped []string) {
	back = e.From
	for _, x := range slices.Backward(before) {
		if x.Task == "" || undone[x.Task] || x.To != back {
			continue
		}
		k := slices.IndexFunc(st.GoalTasks, func(d Delegation) bool { return d.TaskID == x.Task })
		if k < 0 || !st.GoalTasks[k].Terminal() || st.GoalTasks[k].Status == TaskCompleted {
			break
		}
		back, skipped = x.From, append(skipped, x.Task)
	}
	return back, skipped
}

// handoffQueued says hand-off task's prompt hasn't started its turn: still queued behind another, or being sent.
func handoffQueued(queue []QueueEntry, task string) bool {
	return slices.ContainsFunc(queue, func(e QueueEntry) bool {
		return (e.State == EntryPending || e.State == EntrySending) && e.Origin == OriginHandoff && slices.Contains(e.Refs, task)
	})
}

// pendingAttempt says a corrective attempt was sent to a worker that has started no run since.
func pendingAttempt(g Goal, tasks []Delegation) bool {
	for _, a := range g.Attempts {
		i := slices.IndexFunc(tasks, func(x Delegation) bool { return x.TaskID == a.Task })
		if i < 0 {
			continue
		}
		// A run the worker started before the attempt is not the correction.
		if !slices.ContainsFunc(tasks, func(x Delegation) bool {
			return x.ChildID == tasks[i].ChildID && x.CreatedAt >= a.At && x.TaskID != a.Task
		}) {
			return true
		}
	}
	return false
}

// edited marks a goal's checks stale once a worker of it settles with changes on its branch, with changes its previous
// run had gone, or cut short. Diff is the branch's whole change and counts only lines, so any such run counts as an edit.
func edited(st State, t Delegation, status string, d *Decision) {
	// A worker stopped or cancelled mid-run reports no diff, though it may have pushed: count it as an edit.
	cut := status != TaskCompleted && t.ChildID != "" && !t.Home()
	if st.Goal.State != GoalOpen || t.Diff.Files == 0 && !hadChanges(st.GoalTasks, t) && !cut {
		return
	}
	g := *st.Goal
	g.Edits++
	g.UpdatedAt = st.Now
	d.Goals = append(d.Goals, g)
	resend(st, t, d)
}

// hadChanges says the run of t's worker before t left changes on its branch.
func hadChanges(tasks []Delegation, t Delegation) bool {
	for _, x := range slices.Backward(tasks) {
		if x.ChildID == t.ChildID && x.TaskID != t.TaskID && x.CreatedAt <= t.CreatedAt {
			return x.Diff.Files > 0
		}
	}
	return false
}

// resend sends the goal's other tasks again so each shows the goal as it now stands.
func resend(st State, t Delegation, d *Decision) {
	for _, x := range st.GoalTasks {
		if x.TaskID != t.TaskID {
			d.Delegations = append(d.Delegations, x)
		}
	}
}

const goalCols = `id, session_id, owner, text, criteria, retries, attempts, blocker, needs_you, next, state, edits, history, created_at, updated_at`

func putGoal(tx *Tx, g Goal) error {
	criteria, _ := json.Marshal(nonNilList(g.Criteria))
	attempts, _ := json.Marshal(nonNilList(g.Attempts))
	history, _ := json.Marshal(nonNilList(g.History))
	_, err := tx.Exec(`INSERT INTO goals (`+goalCols+`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
		ON CONFLICT (id) DO UPDATE SET owner = excluded.owner, criteria = excluded.criteria, attempts = excluded.attempts, blocker = excluded.blocker,
			needs_you = excluded.needs_you, next = excluded.next, state = excluded.state, edits = excluded.edits, history = excluded.history, updated_at = excluded.updated_at`,
		g.ID, g.Session, g.Owner, g.Text, string(criteria), g.Retries, string(attempts), g.Blocker, g.NeedsYou, g.Next, g.State, g.Edits, string(history), g.CreatedAt, g.UpdatedAt)
	return err
}

func nonNilList[T any](s []T) []T {
	if s == nil {
		return []T{}
	}
	return s
}

func loadGoal(q querier, id string) (*Goal, error) {
	var g Goal
	var criteria, attempts, history string
	err := q.QueryRow(`SELECT `+goalCols+` FROM goals WHERE id = ?`, id).Scan(&g.ID, &g.Session, &g.Owner, &g.Text, &criteria, &g.Retries, &attempts,
		&g.Blocker, &g.NeedsYou, &g.Next, &g.State, &g.Edits, &history, &g.CreatedAt, &g.UpdatedAt)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	for _, x := range []struct {
		raw string
		v   any
	}{{criteria, &g.Criteria}, {attempts, &g.Attempts}, {history, &g.History}} {
		if err := json.Unmarshal([]byte(x.raw), x.v); err != nil {
			return nil, err
		}
	}
	return &g, nil
}

// Goal reads the goal with this id, or nil when there is none.
func (s *Store) Goal(id string) (*Goal, error) { return loadGoal(s.db, id) }

// WireGoal is g as clients show it: each criterion with its latest result.
func WireGoal(g Goal) *proto.BotGoal {
	w := &proto.BotGoal{ID: g.ID, Text: g.Text, Owner: g.Owner, State: g.State, Blocker: g.Blocker, NeedsYou: g.NeedsYou, Next: g.Next, Retries: g.Retries, Attempts: len(g.Attempts)}
	for _, c := range g.Criteria {
		x := proto.BotGoalCriterion{Text: c.Text, Verify: c.Verify, Status: "unchecked"}
		if k, fresh := g.Fresh(c); len(c.Checks) > 0 {
			x.Status, x.Stale, x.Claim, x.How, x.Evidence, x.Revision, x.Reason, x.Next = k.Status, !fresh, k.Claim, k.How, k.Evidence, k.Revision, k.Reason, k.Next
		}
		if n := len(c.Checks); n > 1 {
			x.Previous = c.Checks[n-2].Status
		}
		w.Criteria = append(w.Criteria, x)
	}
	return w
}
