package proto

import "testing"

func TestABotTicketHandNamesTheBotAndTheTicket(t *testing.T) {
	if m := decodeBotVerb(t, string(golden(t, "client", "bot_ticket_hand.json"))); m.BotID != "bot-1" || m.TicketID != "tk-7" {
		t.Fatalf("bot.ticket.hand = %+v", m)
	}
	for _, raw := range []string{
		`{"type":"bot.ticket.hand","id":"1","botId":"bot_a"}`,
		`{"type":"bot.ticket.hand","id":"1","botId":"bot_a","ticketId":""}`,
		`{"type":"bot.ticket.hand","id":"1","ticketId":"tk-7"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Errorf("%s decoded", raw)
		}
	}
}
