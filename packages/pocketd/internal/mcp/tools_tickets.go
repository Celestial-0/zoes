package mcp

import (
	"cmp"
	"context"
	"errors"
	"slices"
	"strings"
	"time"

	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

func init() { botToolLists = append(botToolLists, ticketTools) }

func ticketTools() []Tool {
	return []Tool{
		{Name: "file_ticket", Group: "bots",
			Description: "Bots only, and only when your owner turned tickets on for you. File a code change as a ticket on the Board and a session does it in its own worktree. title says the problem in a few words; prompt is everything the session needs, including any doc or note to update in the same change. Filing the same title as one of your open tickets adds prompt to that ticket as a comment instead. It lands in To do or Queued as your owner set; past your cap of open tickets it is refused, and you tell the owner in chat instead.",
			Schema:      `{"type":"object","properties":{"title":{"type":"string"},"prompt":{"type":"string"}},"required":["title","prompt"]}`,
			Run:         fileTicket},
		{Name: "list_my_tickets", Group: "bots",
			Description: "Bots only. The tickets you filed that are still open, and the last ten you filed that closed: number, title, column, status and why it closed. Read it before filing, so one problem keeps one ticket.",
			Schema:      `{"type":"object","properties":{}}`,
			Run:         listMyTickets},
		{Name: "comment_ticket", Group: "bots",
			Description: "Bots only. Add a comment to a ticket you filed, by its number: what you learned since, or the same failure seen again.",
			Schema:      `{"type":"object","properties":{"number":{"type":"integer"},"text":{"type":"string"}},"required":["number","text"]}`,
			Run:         commentTicket},
		{Name: "start_ticket", Group: "bots",
			Description: "Bots only. Start a ticket your owner handed you, by its number, once you have added what you know to its prompt. prompt replaces the ticket's prompt, so give the whole of it. The ticket must be in To do or Queued; it then runs in a session like any started ticket, and waits in line when the Board is full.",
			Schema:      `{"type":"object","properties":{"number":{"type":"integer"},"prompt":{"type":"string"}},"required":["number","prompt"]}`,
			Run:         startTicket},
	}
}

// callerRun is the bot and the run the calling session runs as.
func callerRun(c *Call) (botstore.Bot, botstore.Run, error) {
	s, err := botStore(c)
	if err != nil {
		return botstore.Bot{}, botstore.Run{}, err
	}
	var hop orch.Hop
	if e := c.Host.Engine(); e != nil && e.Bots != nil {
		hop = e.Bots(c.Caller.ID, "")
	}
	if hop.Caller == nil || hop.Caller.BotID == "" {
		return botstore.Bot{}, botstore.Run{}, fail(orch.CodeForbidden, "Only a bot can call this tool, and this session runs as none")
	}
	b, err := s.Bot(hop.Caller.BotID)
	if err != nil {
		return botstore.Bot{}, botstore.Run{}, fail(orch.CodeNotFound, "Your bot is gone")
	}
	return b, *hop.Caller, nil
}

func ticketBoard(c *Call) (Board, error) {
	if b := c.Host.Board(); b != nil {
		return b, nil
	}
	return nil, fail(orch.CodeUnavailable, "This host has no Board")
}

func fileTicket(_ context.Context, c *Call) (any, error) {
	var a struct{ Title, Prompt string }
	if err := c.args(&a); err != nil {
		return nil, err
	}
	b, run, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	tickets, err := ticketBoard(c)
	if err != nil {
		return nil, err
	}
	if !b.Tickets {
		return nil, fail(orch.CodeForbidden, "Your owner has not turned tickets on for you. For a code change, start a worker: delegate_task with no bot.")
	}
	if b.CodeWork == botstore.CodeNever {
		return nil, fail(orch.CodeForbidden, "Your owner set you never to file tickets. Tell them in chat what needs changing.")
	}
	folder := c.Host.BotProject(run)
	if folder == "" {
		return nil, fail(orch.CodeInvalid, "You have no project on this Mac to file into. Ask the owner to set one in Soul & skills.")
	}
	t, filed, err := tickets.File(board.Filing{BotID: b.ID, BotName: b.Name, RunAt: run.CreatedAt, Title: a.Title, Prompt: a.Prompt,
		Provider: ticketProvider(c), Folder: folder, Queue: b.CodeWork == botstore.CodeQueued, Cap: b.OpenAtOnce}, time.Now())
	var many board.TooMany
	var open board.AlreadyOpen
	switch {
	case errors.As(err, &many):
		return nil, fail(orch.CodeConflict, many.Error())
	case errors.As(err, &open):
		return nil, fail(orch.CodeConflict, open.Error())
	case errors.Is(err, board.ErrInvalid):
		return nil, fail(orch.CodeInvalid, "A ticket needs a title of at most 255 characters and a prompt")
	case err != nil:
		return nil, err
	}
	if !filed {
		return map[string]any{"number": t.Number, "filed": false, "state": t.State,
			"next": "You already had this ticket open, so your prompt went on it as a comment."}, nil
	}
	return map[string]any{"number": t.Number, "filed": true, "state": t.State}, nil
}

// ticketProvider is the agent a bot's ticket runs: the one the bot runs on, else Claude Code.
func ticketProvider(c *Call) string {
	if c.Caller.Provider != "" {
		return c.Caller.Provider
	}
	return "claude"
}

// myTicket is a ticket as list_my_tickets shows it.
type myTicket struct {
	Number    int64  `json:"number"`
	Title     string `json:"title"`
	State     string `json:"state"`
	Status    string `json:"status,omitempty"`
	ClosedWhy string `json:"closedWhy,omitempty"`
}

// closedShown is how many closed tickets list_my_tickets gives, newest first.
const closedShown = 10

func listMyTickets(_ context.Context, c *Call) (any, error) {
	b, _, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	tickets, err := ticketBoard(c)
	if err != nil {
		return nil, err
	}
	all, _ := tickets.Snapshot()
	open, closed := []myTicket{}, []proto.Ticket{}
	for _, t := range all {
		if t.FiledBy != b.ID {
			continue
		}
		if t.State == proto.TicketClosed {
			closed = append(closed, t)
			continue
		}
		open = append(open, myTicket{Number: t.Number, Title: t.Title, State: t.State, Status: t.Status})
	}
	slices.SortStableFunc(closed, func(x, y proto.Ticket) int { return cmp.Compare(x.ClosedAt, y.ClosedAt) })
	recent := []myTicket{}
	for i := len(closed) - 1; i >= 0 && len(recent) < closedShown; i-- {
		t := closed[i]
		recent = append(recent, myTicket{Number: t.Number, Title: t.Title, State: t.State, ClosedWhy: t.ClosedWhy})
	}
	return map[string]any{"open": open, "closed": recent, "cap": b.OpenAtOnce}, nil
}

func commentTicket(_ context.Context, c *Call) (any, error) {
	var a struct {
		Number int64
		Text   string
	}
	if err := c.args(&a); err != nil {
		return nil, err
	}
	b, _, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	tickets, err := ticketBoard(c)
	if err != nil {
		return nil, err
	}
	all, _ := tickets.Snapshot()
	for _, t := range all {
		if t.Number != a.Number {
			continue
		}
		if t.FiledBy != b.ID {
			return nil, fail(orch.CodeForbidden, "You can comment only on tickets you filed")
		}
		if strings.TrimSpace(a.Text) == "" {
			return nil, fail(orch.CodeInvalid, "A comment needs text")
		}
		if err := tickets.Comment(t.ID, terminal.NewID(), b.Name, a.Text, nil, time.Now()); err != nil {
			return nil, err
		}
		return map[string]any{"number": t.Number, "commented": true}, nil
	}
	return nil, fail(orch.CodeNotFound, "No ticket has that number")
}

func startTicket(_ context.Context, c *Call) (any, error) {
	var a struct {
		Number int64
		Prompt string
	}
	if err := c.args(&a); err != nil {
		return nil, err
	}
	b, _, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	tickets, err := ticketBoard(c)
	if err != nil {
		return nil, err
	}
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	all, _ := tickets.Snapshot()
	i := slices.IndexFunc(all, func(t proto.Ticket) bool { return t.Number == a.Number })
	if i < 0 {
		return nil, fail(orch.CodeNotFound, "No ticket has that number")
	}
	t := all[i]
	h, handed, err := s.TicketHandoff(t.ID)
	if err != nil {
		return nil, err
	}
	if !handed || h.BotID != b.ID {
		return nil, fail(orch.CodeForbidden, "You can start only a ticket your owner handed you")
	}
	if t.State != proto.TicketTodo && t.State != proto.TicketQueued {
		return nil, fail(orch.CodeConflict, "This ticket has started already")
	}
	if strings.TrimSpace(a.Prompt) == "" {
		return nil, fail(orch.CodeInvalid, "A ticket needs a prompt")
	}
	now := time.Now()
	t.Prompt = a.Prompt
	started, err := tickets.Save(t, true, now)
	switch {
	case errors.Is(err, board.ErrInvalid):
		return nil, fail(orch.CodeInvalid, "A ticket needs a prompt that is not too long")
	case errors.Is(err, board.ErrStarted), errors.Is(err, board.ErrBusy):
		return nil, fail(orch.CodeConflict, "This ticket has started already")
	case err != nil:
		return nil, err
	}
	if err := tickets.Log(t.ID, b.Name, proto.EventDescribed, "", now); err != nil {
		return nil, err
	}
	return map[string]any{"number": started.Number, "started": true, "state": started.State}, nil
}
