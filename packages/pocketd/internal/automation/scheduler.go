package automation

import (
	"cmp"
	"context"
	"errors"
	"log"
	"slices"
	"sync/atomic"
	"time"

	"pocketd/internal/launch"
	"pocketd/internal/proto"
)

const (
	maxSummaryPolls = 3
	movedWait       = 5 * time.Second
	defaultTick     = 10 * time.Second
	defaultPoll     = time.Second
	// reattachWait is how long after a restart an agent may be missing while
	// its session comes back.
	reattachWait = 30 * time.Second
)

// Starter launches the Session of run runID; runID is the launch's request id.
type Starter func(runID string, a proto.Automation) launch.Result

// Watcher looks at an agent; false when there is no such agent.
type Watcher func(agentID string) (Seen, bool)

type Scheduler struct {
	Store *Store
	Now   func() time.Time
	// Tick is how often due automations are looked for, Poll how often a run's agent is.
	// Zero means 10s and 1s.
	Tick, Poll time.Duration
	Start      Starter
	Watch      Watcher
	// Post puts the prompt of an automation bound to a session into it; ok is false
	// when that session is gone or runs with broader access, and the run starts a new one.
	// after is the session's timeline seq before the prompt went in, and entry its queue entry when it queued behind others.
	Post func(runID string, a proto.Automation) (res launch.Result, after int64, entry string, ok bool)
	// Home puts the prompt of a bot's automation that reports to its Home chat there, as Post does for a session.
	Home func(runID string, a proto.Automation) (res launch.Result, after int64, entry string, ok bool)
	// Turn follows a posted run's own turn, as TurnWatcher finds it, not the session's earlier ones.
	Turn func(after int64, prompt, entry string) Watcher
	// Moved is where a Home chat's end sent a queued entry on: the chat that took it over and its entry there. ok is
	// false while it is nowhere, as when its message was removed.
	Moved func(entry string) (agent, queued string, ok bool)
	// MovedWait is how long a removed entry is looked for before its run is cancelled; zero means 5 seconds.
	MovedWait time.Duration
	// Paused says whether the bot is paused; its wakes are held then, and Release starts them.
	Paused func(bot string) bool
	// OnFinish runs once a run has finished, with it as stored.
	OnFinish func(proto.Run)

	stopped atomic.Bool
}

// Run starts what is due now, then at every Tick on the wall clock: a timer
// set for the next due time would stall while the Mac sleeps. It returns when
// ctx ends, and observers stop with it so their runs stay as they were.
func (s *Scheduler) Run(ctx context.Context) {
	tick := time.NewTicker(cmp.Or(s.Tick, defaultTick))
	defer tick.Stop()
	for {
		s.check()
		select {
		case <-ctx.Done():
			s.stopped.Store(true)
			return
		case <-tick.C:
		}
	}
}

func (s *Scheduler) check() {
	now := s.Now()
	autos, _ := s.Store.Snapshot()
	for _, a := range autos {
		if !a.Enabled || a.NextRunAt == 0 || a.NextRunAt > now.UnixMilli() {
			continue
		}
		if s.paused(a) {
			if _, err := s.Store.Hold(a.ID, "schedule", time.UnixMilli(a.NextRunAt), now); err != nil && !errors.Is(err, ErrUnknown) {
				log.Printf("automations: holding %s: %v", a.ID, err)
			}
			continue
		}
		run, ok := s.Store.Claim(a.ID, time.UnixMilli(a.NextRunAt), now)
		if !ok || run.Status != "pending" {
			continue
		}
		go s.launch(run, a)
	}
}

func (s *Scheduler) paused(a proto.Automation) bool {
	return a.BotID != "" && s.Paused != nil && s.Paused(a.BotID)
}

// Release starts the runs held while bot was paused.
func (s *Scheduler) Release(bot string) {
	autos, runs := s.Store.Snapshot()
	for _, r := range runs {
		i := slices.IndexFunc(autos, func(a proto.Automation) bool { return a.ID == r.AutomationID })
		if r.Status != "held" || i < 0 || autos[i].BotID != bot {
			continue
		}
		if run, ok := s.Store.Unhold(r.ID, s.Now()); ok {
			go s.launch(run, autos[i])
		}
	}
}

// RunNow starts a run of the automation now, ahead of its schedule. A paused bot's, from a webhook or Run now, is held.
func (s *Scheduler) RunNow(id string) (proto.Run, error) {
	if a, ok := s.Store.Automation(id); ok && s.paused(a) {
		return s.Store.Hold(id, "manual", time.Time{}, s.Now())
	}
	run, err := s.Store.Begin(id, s.Now())
	if err != nil {
		return run, err
	}
	a, ok := s.Store.Automation(id)
	if !ok {
		return run, ErrUnknown
	}
	go s.launch(run, a)
	return run, nil
}

// Resume watches again the runs a restart left going.
func (s *Scheduler) Resume() {
	_, runs := s.Store.Snapshot()
	for _, r := range runs {
		if (r.Status == "running" || r.Status == "waiting") && r.AgentID != "" {
			watch := s.Watch
			if r.TurnAfter > 0 || r.TurnPrompt != "" || r.TurnEntry != "" {
				watch = s.Turn(r.TurnAfter, r.TurnPrompt, r.TurnEntry)
			}
			go s.observe(r.ID, watch, true, reattachWait)
		}
	}
}

func (s *Scheduler) launch(run proto.Run, a proto.Automation) {
	watch := s.Watch
	var res launch.Result
	var after int64
	var prompt, entry string
	posted := false
	// A bot's run is a new run of the bot, never a turn in a session it is bound to.
	if a.Bound != "" && a.BotID == "" && s.Post != nil {
		if res, after, entry, posted = s.Post(run.ID, a); posted {
			prompt = a.Prompt
			watch = s.Turn(after, prompt, entry)
		}
	}
	if a.BotID != "" && a.ResultsTo == proto.ResultsHome && s.Home != nil {
		if res, after, entry, posted = s.Home(run.ID, a); posted {
			prompt = Prompt(a)
			watch = s.Turn(after, prompt, entry)
		}
	}
	if !posted {
		res = s.Start(run.ID, a)
	}
	err := s.Store.Update(run.ID, func(r *proto.Run) {
		r.Access = cmp.Or(a.Access, "settings")
		if a.NewWorktree {
			r.Worktree = res.Cwd
		}
		if res.Err != nil {
			r.Status, r.Why, r.FinishedAt = "failed", Plain(res.Err.Message, maxWhy), s.Now().UnixMilli()
			return
		}
		r.Status, r.AgentID, r.TerminalID, r.TurnAfter, r.TurnPrompt, r.TurnEntry = "running", res.AgentID, res.TerminalID, after, prompt, entry
	})
	if err != nil {
		log.Printf("automations: run %s: %v", run.ID, err)
	}
	if res.Err == nil {
		s.observe(run.ID, watch, false, 0)
	} else {
		s.finished(run.ID)
	}
}

// observe follows a run's agent until the run finishes. A missing agent is
// waited for during absentWait before the run counts as closed.
func (s *Scheduler) observe(runID string, watch Watcher, worked bool, absentWait time.Duration) {
	began := s.Now()
	summaryPolls := 0
	removedPolls := 0
	tick := time.NewTicker(cmp.Or(s.Poll, defaultPoll))
	defer tick.Stop()
	for ; ; <-tick.C {
		r, ok := s.Store.Run(runID)
		if !ok || finished(r.Status) || s.stopped.Load() {
			return
		}
		seen, present := watch(r.AgentID)
		if !present && s.Now().Sub(began) < absentWait {
			continue
		}
		worked = worked || seen.Status == "working" || seen.Status == "needsYou"
		next, changed := Step(r, seen, present, worked)
		if !changed {
			continue
		}
		if next.Status == "cancelled" && r.TurnEntry != "" && s.Moved != nil && s.Turn != nil {
			if agent, entry, ok := s.Moved(r.TurnEntry); ok {
				s.Store.Update(runID, func(r *proto.Run) { r.AgentID, r.TurnEntry, r.TurnAfter = agent, entry, 0 })
				watch, began, worked, removedPolls = s.Turn(0, r.TurnPrompt, entry), s.Now(), false, 0
				continue
			}
			if seen.Cancel != "" {
				// The resend lands a moment after the entry is withdrawn.
				if removedPolls++; time.Duration(removedPolls)*cmp.Or(s.Poll, defaultPoll) < cmp.Or(s.MovedWait, movedWait) {
					continue
				}
			}
		}
		// The transcript is read after the turn ends, so its last text can lag the status.
		if next.Status == "succeeded" && next.Summary == "" && summaryPolls < maxSummaryPolls {
			summaryPolls++
			continue
		}
		if finished(next.Status) {
			next.FinishedAt = s.Now().UnixMilli()
		}
		quiet := false
		if a, ok := s.Store.Automation(r.AutomationID); ok && a.OnlyWhenFound && next.Status == "succeeded" {
			if quiet, next.Summary = Quiet(next.Summary); !quiet {
				next.Summary = seen.Summary
			}
		}
		err := s.Store.Update(runID, func(r *proto.Run) {
			r.Status, r.Why, r.Summary, r.FinishedAt, r.Quiet = next.Status, next.Why, next.Summary, next.FinishedAt, quiet
		})
		if err != nil {
			log.Printf("automations: run %s: %v", runID, err)
		}
		if finished(next.Status) {
			s.finished(runID)
		}
	}
}

func (s *Scheduler) finished(runID string) {
	if r, ok := s.Store.Run(runID); ok && s.OnFinish != nil {
		s.OnFinish(r)
	}
}
