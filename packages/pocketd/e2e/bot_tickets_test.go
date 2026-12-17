//go:build unix

package e2e

import (
	"encoding/json"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// A bot's Home chat files a ticket over MCP: it lands on the Board in the column the bot's code work setting says,
// carrying the bot as its filer; filing the same title again adds a comment instead of a second ticket.
func TestABotFilesATicketOverMCPAndTheBoardSaysWhoFiledIt(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapBoard, proto.CapBoardComments)
	phone.Send(map[string]any{"type": "bot.create", "id": "bc", "name": "CI Watch", "project": h.Repo, "job": "Watch CI on main."})
	var botID string
	phone.WaitFor("the bot", func(m Message) bool {
		if m.Type != "bot.list" {
			return false
		}
		var l proto.BotList
		_ = json.Unmarshal([]byte(m.Raw), &l)
		for _, b := range l.Bots {
			if b.Name == "CI Watch" {
				botID = b.ID
			}
		}
		return botID != ""
	})
	phone.Send(map[string]any{"type": "bot.update", "id": "bu", "botId": botID, "patch": map[string]any{"codeWork": "queued", "tickets": true}})
	phone.Send(map[string]any{"type": "bot.open", "id": "bo", "botId": botID})
	var home string
	phone.WaitFor("the bot's Home chat", func(m Message) bool {
		if m.Type == "agent.update" && strings.Contains(m.Raw, `"bot":`) {
			home = m.Agent.ID
		}
		return home != ""
	})
	// A new bot's chat opens with its first-run kickoff turn; the owner writes once it ends.
	phone.WaitFor("the kickoff turn's end", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "result"
	})
	phone.Prompt(home, `mcp file_ticket {"title":"Fix flaky login test","prompt":"Wait for the session cookie."}`)
	var ticket proto.Ticket
	phone.WaitFor("the filed ticket on the Board", func(m Message) bool {
		if m.Type != "board" {
			return false
		}
		var b proto.Board
		_ = json.Unmarshal([]byte(m.Raw), &b)
		for _, x := range b.Tickets {
			if x.Title == "Fix flaky login test" {
				ticket = x
			}
		}
		return ticket.ID != ""
	})
	t.Logf("filed: #%d %q state=%s filedBy=%s filedByName=%q filedRunAt=%d", ticket.Number, ticket.Title, ticket.State, ticket.FiledBy, ticket.FiledByName, ticket.FiledRunAt)
	if ticket.FiledBy != botID || ticket.FiledByName != "CI Watch" || ticket.FiledRunAt == 0 || ticket.State != proto.TicketQueued && ticket.State != proto.TicketLive {
		t.Fatalf("ticket = %+v; want filed by %s into the queue", ticket, botID)
	}
	phone.Prompt(home, `mcp file_ticket {"title":"fix flaky login test","prompt":"Failed again."}`)
	phone.WaitFor("the reply that it commented", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && strings.Contains(m.Raw, `already had this ticket open`)
	})
	phone.Send(map[string]any{"type": "board.comments", "id": "cm", "ticketId": ticket.ID})
	phone.WaitFor("the comment on the one ticket", func(m Message) bool {
		var c proto.TicketComments
		_ = json.Unmarshal([]byte(m.Raw), &c)
		return m.Type == "board.comments" && c.TicketID == ticket.ID && len(c.Comments) == 1 &&
			c.Comments[0].Body == "Failed again." && c.Comments[0].Author == "CI Watch"
	})
	t.Logf("commented on #%d instead of filing a second ticket", ticket.Number)

	phone.Send(map[string]any{"type": "board.close", "id": "cl", "ticketId": ticket.ID})
	phone.WaitFor("the wake in the bot's Home chat", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "user" && strings.Contains(m.Raw, "which you filed, was closed by your owner")
	})
	t.Logf("closing #%d woke CI Watch in its Home chat", ticket.Number)
}
