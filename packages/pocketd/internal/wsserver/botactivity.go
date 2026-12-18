package wsserver

import (
	"cmp"
	"errors"
	"fmt"
	"log"
	"reflect"
	"slices"
	"strings"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

// activityPoll is how often a watched bot's activity is read again for what no store announces: a hand-off's answer
// lives in the orchestrator.
const activityPoll = 5 * time.Second

// activityVerb serves bot.activity to a conn that offers bots.v2. It answers with the bot's activity and has the
// activity feed send it again after each change.
func (c *conn) activityVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	// Listed before the read, so a change committed in between is pushed rather than missed.
	c.activityMu.Lock()
	if c.activityBots == nil {
		c.activityBots, c.activitySuggested = map[string][]proto.ActivityEntry{}, map[string][]proto.Suggestion{}
	}
	c.activityBots[m.BotID] = nil
	c.activityMu.Unlock()
	c.activityFeed()
	if !c.pushActivity(m.ID, m.BotID) {
		c.activityMu.Lock()
		delete(c.activityBots, m.BotID)
		delete(c.activitySuggested, m.BotID)
		c.activityMu.Unlock()
	}
	return nil
}

// activityFeed starts, once per conn, what sends the activity of each bot the conn asked for again whenever a store it
// reads from changes, and now and then for the orchestrator's.
func (c *conn) activityFeed() {
	c.activityMu.Lock()
	if c.activityOn {
		c.activityMu.Unlock()
		return
	}
	c.activityOn = true
	c.activityMu.Unlock()
	changed := make(chan struct{}, 1)
	ping := func() {
		select {
		case changed <- struct{}{}:
		default:
		}
	}
	unsubscribe := c.s.Bots.Subscribe(ping)
	go func() {
		defer unsubscribe()
		tick := time.NewTicker(activityPoll)
		defer tick.Stop()
		for {
			var board, autos <-chan struct{}
			if c.s.Board != nil {
				board = c.s.Board.Changed()
			}
			if c.s.Automations != nil {
				autos = c.s.Automations.Changed()
			}
			select {
			case <-c.ctx.Done():
				return
			case <-changed:
			case <-board:
			case <-autos:
			case <-tick.C:
			}
			c.pushActivities()
		}
	}()
}

// pushActivity sends bot's activity, as the answer to bot.activity id or, with id "", the push after a change, and
// says whether it could. A push that would repeat what this conn was last sent is left out. A bot that is gone is
// answered unknown_bot, and pushed no more.
func (c *conn) pushActivity(id, bot string) bool {
	// Read and sent under one lock, so a snapshot read before a change never lands after the one read after it.
	c.activitySend.Lock()
	defer c.activitySend.Unlock()
	entries, suggested, err := c.readActivity(bot)
	if err != nil {
		if id != "" {
			c.botDone(id, err)
		} else if !errors.Is(err, botstore.ErrUnknown) {
			log.Printf("bots: reading the activity of %s: %v", bot, err)
			return true
		}
		return false
	}
	c.activityMu.Lock()
	last, lastSuggested := c.activityBots[bot], c.activitySuggested[bot]
	c.activityBots[bot], c.activitySuggested[bot] = entries, suggested
	c.activityMu.Unlock()
	if id == "" && last != nil && slices.EqualFunc(last, entries, func(a, b proto.ActivityEntry) bool { return reflect.DeepEqual(a, b) }) &&
		slices.Equal(lastSuggested, suggested) {
		return true
	}
	c.send(proto.NewBotActivity(id, bot, entries, suggested))
	return true
}

// pushActivities sends again the activity of each bot this conn asked for, forgetting the bots that are gone.
func (c *conn) pushActivities() {
	c.activityMu.Lock()
	bots := make([]string, 0, len(c.activityBots))
	for id := range c.activityBots {
		bots = append(bots, id)
	}
	c.activityMu.Unlock()
	for _, id := range bots {
		if !c.pushActivity("", id) {
			c.activityMu.Lock()
			delete(c.activityBots, id)
			delete(c.activitySuggested, id)
			c.activityMu.Unlock()
		}
	}
}

// readActivity gathers what bot id did from each store that knows a part of it, and what a review of it suggests.
func (c *conn) readActivity(id string) ([]proto.ActivityEntry, []proto.Suggestion, error) {
	bot, err := c.s.Bots.Bot(id)
	if err != nil {
		return nil, nil, err
	}
	in := activityInput{Bot: bot}
	if _, in.Memory, err = c.s.Bots.Memory(id); err != nil {
		return nil, nil, err
	}
	if in.Wakes, err = c.s.Bots.WakeRuns(id); err != nil {
		return nil, nil, err
	}
	if c.s.Board != nil {
		in.Tickets, _ = c.s.Board.Snapshot()
	}
	if c.s.Automations != nil {
		in.Autos, in.Runs = c.s.Automations.Snapshot()
	}
	if in.Handoffs, in.Workers, err = c.delegatedBy(id); err != nil {
		return nil, nil, err
	}
	in.Recalled = map[string][]botstore.Fact{}
	for _, w := range in.Workers {
		if in.Recalled[w.ChildID], err = c.s.Bots.Recalled(w.ChildID); err != nil {
			return nil, nil, err
		}
	}
	in.Now = time.Now().UnixMilli()
	return activityEntries(in), c.review(in), nil
}

// review is suggestions for in's bot, less those the owner dismissed. A worker's project is its run's.
func (c *conn) review(in activityInput) []proto.Suggestion {
	if !in.Bot.Reviews || in.Bot.Paused {
		return nil
	}
	dismissed, err := c.s.Bots.DismissedSuggestions(in.Bot.ID)
	if err != nil {
		log.Printf("bots: reading the dismissed suggestions of %s: %v", in.Bot.ID, err)
		return nil
	}
	var f registry.File
	if c.s.Registry != nil {
		f = c.s.Registry.Load()
	}
	paths := projectsAt(in.Bot.Projects, projectPaths(f))
	workerIn := func(agent string) bool {
		r, err := c.s.Bots.RunOfAgent(agent)
		return err == nil && (slices.Contains(in.Bot.Projects, r.Project) || slices.Contains(paths, r.Project))
	}
	return suggestions(in, paths, workerIn, dismissed)
}

func (c *conn) dismissSuggestion(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	c.botDone(m.ID, c.s.Bots.DismissSuggestion(m.BotID, m.SuggestionID))
	return nil
}

// delegatedBy is what sessions that run as bot id delegated: the jobs handed to other bots, and the workers.
func (c *conn) delegatedBy(id string) ([]handoff, []orch.Delegation, error) {
	if c.s.Orch == nil {
		return nil, nil, nil
	}
	agents, err := c.s.Bots.AgentsOf(id)
	if err != nil || len(agents) == 0 {
		return nil, nil, err
	}
	args := make([]any, len(agents))
	for i, a := range agents {
		args[i] = a
	}
	tasks, err := c.s.Orch.Store().Delegations(`parent_id IN (?`+strings.Repeat(`, ?`, len(agents)-1)+`) ORDER BY created_at DESC LIMIT 200`, args...)
	if err != nil {
		return nil, nil, err
	}
	all, err := c.s.Bots.Bots()
	if err != nil {
		return nil, nil, err
	}
	names, takers := map[string]string{}, map[string]botstore.Bot{}
	for _, b := range all {
		names[b.ID], takers[b.ID] = b.Name, b
	}
	var out []handoff
	var workers []orch.Delegation
	for _, t := range tasks {
		if t.BotID == "" {
			workers = append(workers, t)
			continue
		}
		h := handoff{ID: t.TaskID, To: cmp.Or(names[t.BotID], t.Bot), Title: t.Title, Status: t.Status, Summary: t.Summary, At: t.CreatedAt}
		for _, w := range takers[t.BotID].BotWakes {
			if w.From == id && w.Enabled {
				h.Due = t.CreatedAt + int64(w.AnswerWithinHours)*time.Hour.Milliseconds()
			}
		}
		out = append(out, h)
	}
	return out, workers, nil
}

// handoff is a job a bot handed to another bot, with how far the other bot got. Due is when the other bot's rule wants
// its answer by (unix ms), 0 when no rule does.
type handoff struct {
	ID, To, Title, Status, Summary string
	At, Due                        int64
}

// activityInput is everything a bot's activity is made of.
type activityInput struct {
	Bot      botstore.Bot
	Tickets  []proto.Ticket
	Memory   []botstore.MemoryEntry
	Autos    []proto.Automation
	Runs     []proto.Run
	Wakes    []botstore.WakeRun
	Handoffs []handoff
	Workers  []orch.Delegation
	Recalled map[string][]botstore.Fact // by worker session: what its preamble quoted
	Now      int64                      // unix ms
}

// activityEntries is the bot's activity, newest first, at most proto.MaxActivity: the tickets it filed, the runs its
// wakes started, the jobs it handed on, its workers and the changes to its memory.
func activityEntries(in activityInput) []proto.ActivityEntry {
	out := []proto.ActivityEntry{}
	for _, t := range in.Tickets {
		if t.FiledBy == in.Bot.ID && t.ClosedWhy != proto.ClosedDeleted {
			out = append(out, ticketEntry(t))
		}
	}
	autos := map[string]proto.Automation{}
	for _, a := range in.Autos {
		if a.BotID == in.Bot.ID {
			autos[a.ID] = a
		}
	}
	for _, r := range in.Runs {
		if a, ok := autos[r.AutomationID]; ok && r.Status != "skipped" {
			out = append(out, runEntry(a, r))
		}
	}
	for _, w := range in.Wakes {
		out = append(out, wakeEntry(w))
	}
	for _, h := range in.Handoffs {
		out = append(out, handoffEntry(h, in.Now))
	}
	for _, t := range in.Workers {
		out = append(out, workerEntry(t, in.Recalled[t.ChildID]))
	}
	for _, m := range in.Memory {
		out = append(out, memoryEntry(m))
	}
	slices.SortStableFunc(out, func(a, b proto.ActivityEntry) int {
		return cmp.Or(cmp.Compare(b.At, a.At), strings.Compare(b.ID, a.ID))
	})
	return out[:min(len(out), proto.MaxActivity)]
}

func ticketEntry(t proto.Ticket) proto.ActivityEntry {
	return proto.ActivityEntry{
		ID: "ticket:" + t.ID, Kind: proto.ActivityTicket, At: cmp.Or(t.ChangedAt, t.CreatedAt), Title: t.Title, State: t.State,
		TicketID: t.ID, Number: t.Number, Status: t.Status, ClosedWhy: t.ClosedWhy,
	}
}

// runEntry is a run of an automation of the bot; a run whose wake is a webhook reads as one even when the owner started it,
// as pocketd can't tell the two apart.
func runEntry(a proto.Automation, r proto.Run) proto.ActivityEntry {
	trigger := proto.TriggerSchedule
	switch {
	case r.Trigger == "manual" && a.Webhook:
		trigger = proto.TriggerWebhook
	case r.Trigger == "manual":
		trigger = proto.TriggerManual
	}
	state, line, bucket := proto.RunWorking, "", proto.BucketDone
	switch r.Status {
	case "succeeded":
		state, line = proto.RunDone, r.Summary
		if r.Quiet {
			state = proto.RunQuiet
		}
	case "failed", "cancelled":
		state, line = proto.RunFailed, r.Why
	case "held":
		state, bucket = proto.RunHeld, proto.BucketNext
	}
	if state == proto.RunWorking {
		bucket = proto.BucketNow
	}
	return proto.ActivityEntry{
		ID: "run:" + r.ID, Kind: proto.ActivityRun, At: r.StartedAt, Title: runTitle(wokeBy(trigger, 0, ""), line), State: state,
		Trigger: trigger, AutomationID: r.AutomationID, AgentID: r.AgentID, EndedAt: r.FinishedAt, Bucket: bucket,
	}
}

func wakeEntry(w botstore.WakeRun) proto.ActivityEntry {
	state, line, bucket := proto.RunWorking, "", proto.BucketNow
	switch w.Outcome {
	case botstore.OutcomeDone, botstore.OutcomeQuiet, botstore.OutcomeFailed:
		state, line, bucket = w.Outcome, w.Summary, proto.BucketDone
	}
	return proto.ActivityEntry{
		ID: "run:" + w.ID, Kind: proto.ActivityRun, At: w.StartedAt, Title: runTitle(wokeBy(proto.TriggerTicket, w.TicketNumber, w.Change), line), State: state,
		Trigger: proto.TriggerTicket, AgentID: w.Agent, EndedAt: w.EndedAt, Bucket: bucket,
	}
}

// wokeBy is how a run's title starts: what woke it.
func wokeBy(trigger string, ticket int64, change string) string {
	switch trigger {
	case proto.TriggerWebhook:
		return "Woke on a webhook"
	case proto.TriggerManual:
		return "Ran now"
	case proto.TriggerTicket:
		what := map[string]string{botstore.WakeMerged: "merged", botstore.WakeFailed: "failed", botstore.WakeClosed: "closed"}[change]
		return fmt.Sprintf("Woke because #%d %s", ticket, what)
	}
	return "Woke on schedule"
}

func runTitle(lead, line string) string {
	if line == "" {
		return lead
	}
	return lead + ": " + line
}

func handoffEntry(h handoff, now int64) proto.ActivityEntry {
	state, detail, bucket := proto.HandoffSent, "", proto.BucketNow
	if h.Status == orch.TaskCompleted || h.Status == orch.TaskFailed || h.Status == orch.TaskCancelled {
		bucket = proto.BucketDone
	}
	switch h.Status {
	case orch.TaskCompleted:
		state, detail = proto.HandoffAnswered, automation.Plain(h.Summary, 120)
	case orch.TaskFailed, orch.TaskCancelled:
		state = proto.HandoffNoAnswer
	default:
		if h.Due > 0 && now > h.Due {
			state = proto.HandoffNoAnswer
		}
	}
	return proto.ActivityEntry{
		ID: "handoff:" + h.ID, Kind: proto.ActivityHandoff, At: h.At, Title: "Asked " + h.To + ": " + automation.Plain(h.Title, 120), State: state, Detail: detail, Bucket: bucket,
	}
}

func workerEntry(t orch.Delegation, recalled []botstore.Fact) proto.ActivityEntry {
	bucket := proto.BucketNow
	switch {
	case t.Terminal():
		bucket = proto.BucketDone
	case t.Status == orch.TaskQueued:
		bucket = proto.BucketNext
	}
	return proto.ActivityEntry{
		ID: "worker:" + t.TaskID, Kind: proto.ActivityWorker, At: cmp.Or(t.SettledAt, t.CreatedAt), Title: automation.Plain(t.Title, 120), State: t.Status,
		Detail: automation.Plain(cmp.Or(t.Error, t.Summary), 120), AgentID: t.ChildID, EndedAt: t.SettledAt, Bucket: bucket, PR: t.PR,
		Recalled: recalledFacts(recalled),
	}
}

func recalledFacts(fs []botstore.Fact) []proto.Recalled {
	var out []proto.Recalled
	for _, f := range fs {
		out = append(out, proto.Recalled{ID: f.ID, Text: f.Text, Project: f.Project, Source: proto.MemorySource{Kind: f.SourceKind, Label: f.SourceLabel}})
	}
	return out
}

func memoryEntry(e botstore.MemoryEntry) proto.ActivityEntry {
	if e.Change == botstore.ChangeTidied {
		out := proto.ActivityEntry{ID: "memory:" + e.ID, Kind: proto.ActivityMemory, At: e.At, Title: e.Text, State: e.Change, Detail: "nightly tidy-up"}
		if e.Undoable {
			out.Undo = e.ID
		}
		return out
	}
	lead := map[string]string{
		botstore.ChangeAdded: "Remembered", botstore.ChangeKept: "Kept", botstore.ChangeArchived: "Archived",
		botstore.ChangeEdited: "Edited", botstore.ChangeForgotten: "Forgot",
	}[e.Change]
	detail := ""
	switch {
	case e.Actor == botstore.ActorOwner:
		detail = "by you"
	case e.Source != "":
		detail = "from " + e.Source
	}
	out := proto.ActivityEntry{ID: "memory:" + e.ID, Kind: proto.ActivityMemory, At: e.At, Title: lead + " “" + e.Text + "”", State: e.Change, Detail: detail}
	if e.Undoable {
		out.Undo = e.ID
	}
	return out
}
