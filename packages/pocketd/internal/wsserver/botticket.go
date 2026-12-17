package wsserver

import (
	"errors"
	"fmt"
	"slices"
	"time"

	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// handTicket serves bot.ticket.hand: the owner hands a To do or Queued ticket to a bot, which is told in its Home chat
// and may then start the ticket with a prompt of its own.
func (c *conn) handTicket(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	bot, err := c.s.Bots.Bot(m.BotID)
	switch {
	case err != nil:
		c.botDone(m.ID, err)
	case bot.Paused:
		c.send(proto.NewErrorCode(m.ID, proto.CodeBotPaused, bot.Name+" is paused"))
	case c.s.Board == nil || c.s.WakeBot == nil:
		c.send(proto.NewError(m.ID, "This host runs no bots"))
	default:
		var refused ticketRefusal
		wake, err := c.hand(bot, m.TicketID)
		switch {
		case errors.As(err, &refused):
			c.send(proto.NewErrorCode(m.ID, refused.code, refused.message))
		case err != nil:
			c.botDone(m.ID, err)
		default:
			// Waking a bot with no Home chat launches one, which can take a while: the connection's other frames go on.
			go func() { c.botDone(m.ID, wake()) }()
		}
	}
	return nil
}

// hand records bot as the ticket's and returns the wake that tells the bot.
func (c *conn) hand(bot botstore.Bot, ticketID string) (func() error, error) {
	t, ok := c.s.Board.Ticket(ticketID)
	if !ok {
		return nil, ticketRefusal{proto.CodeUnknownTicket, "This ticket no longer exists"}
	}
	if t.State != proto.TicketTodo && t.State != proto.TicketQueued {
		return nil, ticketRefusal{proto.CodeTicketBusy, "Only a ticket in To do or Queued can be handed to a bot"}
	}
	now := time.Now()
	// A Queued ticket goes back to To do, so a free slot can't start it before the bot has added what it knows.
	if t.State == proto.TicketQueued {
		if err := c.s.Board.MoveIfUnchanged(t.ID, proto.TicketTodo, "", &t.ChangedAt, now); errors.Is(err, board.ErrBusy) {
			return nil, ticketRefusal{proto.CodeTicketBusy, "This ticket just started"}
		} else if err != nil {
			return nil, err
		}
	}
	at := now.UnixMilli()
	if err := c.s.Bots.HandTicket(t.ID, bot.ID, at); err != nil {
		return nil, err
	}
	return func() error { return c.s.WakeBot(bot.ID, fmt.Sprintf("handoff_%s_%d", t.ID, at), handoffText(t)) }, nil
}

// ticketRefusal is a hand that botDone answers with its code.
type ticketRefusal struct{ code, message string }

func (r ticketRefusal) Error() string { return r.message }

// handoffText is the turn that tells a bot its owner handed it t.
func handoffText(t proto.Ticket) string {
	return fmt.Sprintf("Your owner handed you ticket #%d %q. Its prompt now reads:\n\n%s\n\n"+
		"Add what you know to the prompt, then start the ticket with the start_ticket tool, passing the whole prompt. "+
		"The code still runs in a ticket session; you never change the project yourself.", t.Number, t.Title, t.Prompt)
}
