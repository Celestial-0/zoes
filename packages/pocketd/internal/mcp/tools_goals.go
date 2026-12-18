package mcp

import (
	"context"
	"encoding/json"
	"fmt"

	"pocketd/internal/orch"
)

func init() { botToolLists = append(botToolLists, goalTools) }

const checkSchema = `{"type":"object","required":["status"],"properties":{"status":{"type":"string","enum":["passed","failed","unverified"]},` +
	`"how":{"type":"string","description":"What was run or looked at: the command, test or steps."},` +
	`"evidence":{"type":"string","description":"What it showed: the output lines, the test report, or a link to them or a capture."},` +
	`"revision":{"type":"string","description":"The commit checked; needed with passed or failed unless claim."},` +
	`"reason":{"type":"string","description":"unverified: why it couldn't be checked (a missing tool, access or a skipped test)."},` +
	`"next":{"type":"string","description":"unverified: what would check it."},` +
	`"claim":{"type":"boolean","description":"true when you only pass on what a worker said; nobody ran it."}}}`

func goalTools() []Tool {
	return []Tool{
		{Name: "goal_open", Group: "bots",
			Description: "Bots only. Open a goal for a request the owner made: their words, the criteria that say it is met, and how many corrective attempts (retries, 0 to 3) they allow. Pass its id as goal to delegate_task for each worker or hand-off, so the owner sees one request across them.",
			Schema: `{"type":"object","required":["text"],"properties":{"text":{"type":"string"},"criteria":{"type":"array","items":{"type":"object","required":["text"],"properties":{"text":{"type":"string"},` +
				`"verify":{"type":"boolean","description":"Only a check you ran meets it, not a worker's word; set it for a behaviour the owner asked to be proven."}}}},"retries":{"type":"integer","minimum":0,"maximum":3},"clientRequestId":{"type":"string"}}}`,
			Run: goalCommand(orch.CmdGoalOpen)},
		{Name: "goal_check", Group: "bots",
			Description: "Bots only. Record a result against one criterion of your goal: passed or failed with what you checked and what you saw, or unverified with why and what would check it. A worker's word is a claim. A worker's later edit makes the result stale until you check again.",
			Schema:      `{"type":"object","required":["goalId","criterion","check"],"properties":{"goalId":{"type":"string"},"criterion":{"type":"string","description":"Its id, as c1."},"taskId":{"type":"string","description":"The worker's result you checked; goal_retry sends only that worker back."},"check":` + checkSchema + `}}`,
			Run:         goalCommand(orch.CmdGoalCheck)},
		{Name: "goal_retry", Group: "bots",
			Description: "Bots only. Send a failed criterion back to the worker whose result failed it, in the same worktree, within the retries the owner allowed. Record the failure with goal_check and this taskId first. The same failed result sent twice starts one attempt. Something unverified, missing access or an unclear requirement goes to the owner instead.",
			Schema:      `{"type":"object","required":["goalId","taskId","criterion"],"properties":{"goalId":{"type":"string"},"taskId":{"type":"string"},"criterion":{"type":"string"},"expected":{"type":"string","description":"The behaviour the criterion wants."}}}`,
			Run:         goalCommand(orch.CmdGoalRetry)},
		{Name: "goal_update", Group: "bots",
			Description: "Bots only. Say what your goal waits on (blocker), the decision only the owner can make (needsYou) and the next step, or mark it done. Done is refused while a worker of it runs or a criterion doesn't hold; only the owner closes a goal that falls short.",
			Schema:      `{"type":"object","required":["goalId"],"properties":{"goalId":{"type":"string"},"blocker":{"type":"string"},"needsYou":{"type":"string"},"next":{"type":"string"},"state":{"type":"string","enum":["done"]}}}`,
			Run:         goalCommand(orch.CmdGoalUpdate)},
		{Name: "goal_status", Group: "bots",
			Description: "Bots only. Read a goal: each criterion and its latest result, the retries used, what it waits on, and its tasks.",
			Schema:      `{"type":"object","required":["goalId"],"properties":{"goalId":{"type":"string"}}}`,
			Run:         goalStatus},
	}
}

func goalCommand(kind string) func(context.Context, *Call) (any, error) {
	return func(_ context.Context, c *Call) (any, error) {
		var p struct {
			orch.GoalPayload
			ClientRequestID string `json:"clientRequestId"`
		}
		if err := c.args(&p); err != nil {
			return nil, err
		}
		bot, err := callerBot(c)
		if err != nil {
			return nil, err
		}
		p.Owner = false
		if kind != orch.CmdGoalOpen && p.GoalID == "" {
			return nil, fail(orch.CodeInvalid, "goalId is required")
		}
		r, err := c.dispatch(orch.NewCommand(commandID(c, kind, p.ClientRequestID), kind, c.Caller.ID, p.GoalPayload))
		if err != nil {
			return nil, err
		}
		id := p.GoalID
		if kind == orch.CmdGoalOpen {
			var g orch.Goal
			if err := json.Unmarshal(r.Result, &g); err != nil {
				return nil, err
			}
			id = g.ID
		}
		return goalView(c, id, bot)
	}
}

func goalStatus(_ context.Context, c *Call) (any, error) {
	var p struct {
		GoalID string `json:"goalId"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	bot, err := callerBot(c)
	if err != nil {
		return nil, err
	}
	return goalView(c, p.GoalID, bot)
}

type goalTask struct {
	TaskID string `json:"taskId"`
	Title  string `json:"title"`
	Status string `json:"status"`
	PR     string `json:"pr,omitempty"`
}

// goalView is the goal as the bot reads it, with its tasks.
func goalView(c *Call, id, bot string) (any, error) {
	store := c.Host.Engine().Store()
	// Tasks first, then the row the owner check uses: a task the next owner added exists only after the hand-off, so a
	// bot that handed the goal on reads nothing, even on a replay.
	ts, err := store.Delegations(`goal_id = ? AND goal_id != '' ORDER BY created_at, task_id`, id)
	if err != nil {
		return nil, err
	}
	g, err := store.Goal(id)
	if err != nil {
		return nil, err
	}
	if g == nil || g.Owner != bot {
		return nil, fail(orch.CodeNotFound, "Unknown goal "+id)
	}
	tasks := make([]goalTask, 0, len(ts))
	for _, t := range ts {
		x := goalTask{TaskID: t.TaskID, Title: t.Title, Status: t.Status}
		if t.PR.Number > 0 {
			x.PR = fmt.Sprintf("https://github.com/%s/pull/%d", t.PR.Repo, t.PR.Number)
		}
		tasks = append(tasks, x)
	}
	return map[string]any{"goalId": g.ID, "state": g.State, "summary": orch.GoalText(*g), "criteria": orch.WireGoal(*g).Criteria, "unmet": g.Unmet(), "blocker": g.Blocker, "needsYou": g.NeedsYou, "next": g.Next, "tasks": tasks}, nil
}
