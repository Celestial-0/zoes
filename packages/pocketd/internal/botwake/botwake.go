// Package botwake wakes a bot when a ticket it filed is merged, fails or is closed.
package botwake

import (
	"context"
	"fmt"
	"log"
	"slices"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// Change is the wake ticket t has reached, or "".
func Change(t proto.Ticket) string {
	switch {
	case t.State == proto.TicketClosed && t.ClosedWhy == proto.ClosedMerged:
		return botstore.WakeMerged
	case t.State == proto.TicketClosed && t.ClosedWhy == proto.ClosedByUser:
		return botstore.WakeClosed
	case t.State == proto.TicketLive && t.Status == proto.TicketFailed:
		return botstore.WakeFailed
	}
	return ""
}

// Mark names the change ticket t is in apart from an earlier one of the same kind, by the run that failed or when it
// closed, so a retried ticket that fails again wakes its bot again. "" for no change.
func Mark(t proto.Ticket) string {
	switch c := Change(t); c {
	case "":
		return ""
	case botstore.WakeFailed:
		return c + ":" + t.AgentID
	default:
		return fmt.Sprintf("%s:%d", c, t.ClosedAt)
	}
}

// Due is a ticket change its bot has not been told of; Wake false means it is only recorded.
type Due struct {
	Bot          botstore.Bot
	Ticket       proto.Ticket
	Change, Mark string
	Wake         bool
}

// Dues are the changes in tickets that bots, by id, have not been told of.
func Dues(tickets []proto.Ticket, told map[string]string, bots map[string]botstore.Bot) []Due {
	var due []Due
	for _, t := range tickets {
		mark := Mark(t)
		if t.FiledBy == "" || mark == "" || told[t.ID] == mark {
			continue
		}
		b, ok := bots[t.FiledBy]
		if !ok || b.Paused {
			continue
		}
		change := Change(t)
		due = append(due, Due{Bot: b, Ticket: t, Change: change, Mark: mark, Wake: !slices.Contains(b.QuietTicketChanges, change)})
	}
	return due
}

func Text(d Due) string {
	what := "was closed by your owner"
	switch d.Change {
	case botstore.WakeMerged:
		what = "was merged"
	case botstore.WakeFailed:
		what = "failed"
	}
	s := fmt.Sprintf("Ticket #%d %q, which you filed, %s.", d.Ticket.Number, d.Ticket.Title, what)
	if d.Change == botstore.WakeFailed && d.Ticket.Why != "" {
		s += " Why: " + d.Ticket.Why
	}
	s += " Check what it means for your job, remember what is worth keeping, and file or comment on a ticket if more code must change."
	if d.Bot.TicketOnlyFound {
		s += "\n\n" + automation.QuietAsk
	}
	return s
}

// Watcher tells bots of changes to the tickets they filed, as Board saves them.
type Watcher struct {
	Tickets interface {
		Snapshot() ([]proto.Ticket, int)
		Changed() <-chan struct{}
	}
	Bots *botstore.Store
	// Wake gets the same key for the same change, so a retry after a crash sends it once.
	Wake func(botID, key, text string) (Sent, error)
	// Runs records each wake sent for Activity; nil records none.
	Runs *Runs
}

// retry is how often a change whose wake failed is tried again.
const retry = 30 * time.Second

func (w *Watcher) Run(ctx context.Context) {
	if w.Runs != nil {
		w.Runs.Resume(ctx)
	}
	for {
		changed := w.Tickets.Changed()
		w.once(ctx)
		select {
		case <-ctx.Done():
			return
		case <-changed:
		case <-time.After(retry):
		}
	}
}

func (w *Watcher) once(ctx context.Context) {
	told, err := w.Bots.TicketsTold()
	if err != nil {
		log.Printf("botwake: %v", err)
		return
	}
	all, err := w.Bots.Bots()
	if err != nil {
		log.Printf("botwake: %v", err)
		return
	}
	bots := map[string]botstore.Bot{}
	for _, b := range all {
		bots[b.ID] = b
	}
	tickets, _ := w.Tickets.Snapshot()
	for _, d := range Dues(tickets, told, bots) {
		if d.Wake {
			key, text := d.Ticket.ID+"_"+d.Mark, Text(d)
			sent, err := w.Wake(d.Bot.ID, key, text)
			if err != nil {
				log.Printf("botwake: waking %s for #%d: %v", d.Bot.ID, d.Ticket.Number, err)
				continue
			}
			if w.Runs != nil {
				w.Runs.Begin(ctx, d, key, text, sent)
			}
		}
		if err := w.Bots.SetTicketTold(d.Ticket.ID, d.Mark); err != nil {
			log.Printf("botwake: %v", err)
		}
	}
}
