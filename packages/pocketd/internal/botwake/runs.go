package botwake

import (
	"cmp"
	"context"
	"log"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

const (
	defaultPoll = time.Second
	// reattachWait is how long after a restart a Home chat may be missing while its session comes back.
	reattachWait = 30 * time.Second
	// summaryPolls is how many looks a finished turn gets for its last text, which can lag the status.
	summaryPolls = 3
	// movedWait is how long a queue entry that was withdrawn may be nowhere before it counts as removed.
	movedWait = 5 * time.Second
)

// Sent is a wake turn queued in a bot's Home chat: the chat, its timeline seq before the turn went in, and the turn's
// queue entry.
type Sent struct {
	Agent string
	After int64
	Entry string
}

// Runs records the turns that wakes queue for Activity and follows each to its end.
type Runs struct {
	Bots *botstore.Store
	// Watch follows one turn of a Home chat, as automation.TurnWatcher does.
	Watch func(after int64, prompt, entry string) automation.Watcher
	Now   func() time.Time
	// Poll is how often a turn is looked at; zero means a second.
	Poll time.Duration
	// Moved is where a Home chat's end sent a queued entry on: the chat that took it over and its entry there. ok is
	// false while it is nowhere, as when the owner removed it.
	Moved func(entry string) (agent, queued string, ok bool)
	// MovedWait is how long a removed entry is looked for before the run fails; zero means 5 seconds.
	MovedWait time.Duration
}

// Begin records the wake d sent as run of its bot and follows it until it ends or ctx does. The same key to the same
// chat is the same run.
func (r *Runs) Begin(ctx context.Context, d Due, key, text string, s Sent) {
	run := botstore.WakeRun{
		ID: "wake_" + key + "_" + s.Agent, BotID: d.Bot.ID, TicketID: d.Ticket.ID, TicketNumber: d.Ticket.Number, Change: d.Change,
		Agent: s.Agent, StartedAt: r.Now().UnixMilli(), TurnAfter: s.After, TurnPrompt: text, TurnEntry: s.Entry,
	}
	added, err := r.Bots.BeginWakeRun(run)
	if err != nil {
		log.Printf("botwake: recording the wake of %s for #%d: %v", d.Bot.ID, d.Ticket.Number, err)
		return
	}
	if added {
		go r.follow(ctx, run, false)
	}
}

// Resume follows again the turns a restart left going.
func (r *Runs) Resume(ctx context.Context) {
	open, err := r.Bots.OpenWakeRuns()
	if err != nil {
		log.Printf("botwake: %v", err)
		return
	}
	for _, run := range open {
		go r.follow(ctx, run, true)
	}
}

// follow looks at run's turn until it ends. A restart leaves the run as it was, to be followed again once pocketd is
// back. A turn whose queue entry went with its Home chat to the next one is followed there.
func (r *Runs) follow(ctx context.Context, run botstore.WakeRun, resumed bool) {
	watch := r.Watch(run.TurnAfter, run.TurnPrompt, run.TurnEntry)
	began := r.Now()
	absentWait := time.Duration(0)
	if resumed {
		absentWait = reattachWait
	}
	worked, polls := resumed, 0
	var removed time.Time
	tick := time.NewTicker(cmp.Or(r.Poll, defaultPoll))
	defer tick.Stop()
	for {
		seen, present := watch(run.Agent)
		if present || r.Now().Sub(began) >= absentWait {
			worked = worked || seen.Status == "working" || seen.Status == "needsYou"
			next, _ := automation.Step(proto.Run{Status: "running"}, seen, present, worked)
			outcome, line := ended(next)
			if outcome == botstore.OutcomeFailed && run.TurnEntry != "" && r.Moved != nil {
				if agent, entry, ok := r.Moved(run.TurnEntry); ok {
					if err := r.Bots.RebindWakeRun(run.ID, agent, entry); err != nil {
						log.Printf("botwake: moving the wake run %s to %s: %v", run.ID, agent, err)
					}
					run.Agent, run.TurnEntry, run.TurnAfter = agent, entry, 0
					watch, began, worked, polls, removed = r.Watch(0, run.TurnPrompt, entry), r.Now(), false, 0, time.Time{}
					outcome = ""
				} else if seen.Cancel != "" {
					// The resend lands a moment after the entry is withdrawn.
					if removed.IsZero() {
						removed = r.Now()
					}
					if r.Now().Sub(removed) < cmp.Or(r.MovedWait, movedWait) {
						outcome = ""
					}
				}
			}
			// The transcript is read after the turn ends, so its last text can lag the status.
			if outcome == botstore.OutcomeDone && line == "" && polls < summaryPolls {
				polls++
			} else if outcome != "" {
				if b, err := r.Bots.Bot(run.BotID); outcome == botstore.OutcomeDone && err == nil && b.TicketOnlyFound {
					if quiet, why := automation.Quiet(line); quiet {
						outcome, line = botstore.OutcomeQuiet, why
					}
				}
				if err := r.Bots.EndWakeRun(run.ID, r.Now().UnixMilli(), outcome, line); err != nil {
					log.Printf("botwake: ending the wake run %s: %v", run.ID, err)
				}
				return
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-tick.C:
		}
	}
}

// ended is how a turn that Step left in r ended, with its one line; "" while it goes on.
func ended(r proto.Run) (string, string) {
	switch r.Status {
	case "succeeded":
		return botstore.OutcomeDone, r.Summary
	case "failed", "cancelled":
		return botstore.OutcomeFailed, r.Why
	}
	return "", ""
}
