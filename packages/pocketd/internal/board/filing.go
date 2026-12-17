package board

import (
	"fmt"
	"strings"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

// Filing is a ticket a bot files: it lands in Queued when Queue says, else To do, unless the bot already has Cap open
// tickets.
type Filing struct {
	BotID, BotName                  string
	RunAt                           int64 // unix ms the filing run started; 0 for none
	Title, Prompt, Provider, Folder string
	Queue                           bool
	Cap                             int
}

// TooMany is a filing refused because the bot has Cap open tickets already.
type TooMany struct{ Open, Cap int }

func (e TooMany) Error() string {
	return fmt.Sprintf("You have %d open tickets, the most you may have. Tell the owner in chat instead of filing another.", e.Open)
}

// AlreadyOpen is a filing whose ticket is open already but whose prompt is too long to go on it as a comment.
type AlreadyOpen struct{ Number int64 }

func (e AlreadyOpen) Error() string {
	return fmt.Sprintf("You already have this open as ticket #%d, and your prompt is too long for a comment. Add only what is new with comment_ticket, in at most %d bytes.", e.Number, proto.MaxTicketComment)
}

// File adds f as a ticket and gives it with true. An open ticket the same bot filed under the same title, ignoring
// case, takes f's prompt as a comment instead, and is given with false: one ticket per problem.
func (s *Store) File(f Filing, now time.Time) (proto.Ticket, bool, error) {
	f.Title, f.Prompt = strings.TrimSpace(f.Title), strings.TrimSpace(f.Prompt)
	var t proto.Ticket
	filed := false
	err := s.commit(func(b *File) error {
		open := 0
		for _, x := range b.Tickets {
			if x.FiledBy != f.BotID || x.State == proto.TicketClosed {
				continue
			}
			if strings.EqualFold(strings.TrimSpace(x.Title), f.Title) {
				t = x
				return errNoChange
			}
			open++
		}
		if open >= f.Cap {
			return TooMany{Open: open, Cap: f.Cap}
		}
		t = proto.Ticket{ID: terminal.NewID(), Title: f.Title, Prompt: f.Prompt, Provider: f.Provider, Folder: f.Folder,
			Number: b.NextNumber(), State: proto.TicketTodo, Order: b.nextOrder(), CreatedAt: now.UnixMilli(), ChangedAt: now.UnixMilli(),
			FiledBy: f.BotID, FiledByName: f.BotName, FiledRunAt: f.RunAt}
		if !t.Valid() {
			return ErrInvalid
		}
		if f.Queue {
			b.enqueue(&t, now)
		}
		b.Tickets = append(b.Tickets, t)
		filed = true
		return nil
	})
	if err != nil || filed {
		return t, filed, err
	}
	if len(f.Prompt) > proto.MaxTicketComment {
		return t, false, AlreadyOpen{Number: t.Number}
	}
	return t, false, s.Comment(t.ID, terminal.NewID(), f.BotName, f.Prompt, nil, now)
}
