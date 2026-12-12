package proto

import "pocketd/internal/botstore"

// CapBotsHost gates bot.host.open and bot.host.pull: what the owner's pocketd asks a linked host's pocketd to run a
// bot there. No desktop or phone sends them.
const CapBotsHost = "bots.host.v1"

// bot.host.open ships the bot and opens its Home chat on this host: From is the sending computer's host id, Secrets
// its connectors' secrets by secret store item, kept in memory for its runs only. bot.host.pull asks for the bot's
// folder and facts back.
var botHostVerbs = map[string]verbDecoder{
	"bot.host.open": func(f fields, m *ClientMessage) bool {
		m.Shipment = new(botstore.Shipment)
		return f.text("from", &m.From) && f.get("shipment", m.Shipment) && m.Shipment.Bot.ID != "" &&
			f.optionalString("groupId", &m.GroupID) && (!f.has("secrets") || f.get("secrets", &m.Secrets))
	},
	"bot.host.pull": botRef,
}

func botHostVerb(f fields, m *ClientMessage) (handled, ok bool) {
	decode, handled := botHostVerbs[m.Type]
	return handled, handled && decode(f, m)
}

// BotHostOpened answers bot.host.open with the bot's Home chat on this host.
type BotHostOpened struct {
	Type    string `json:"type"`
	ID      string `json:"id"`
	AgentID string `json:"agentId"`
}

// BotHostShipment answers bot.host.pull with the bot as this host has it now.
type BotHostShipment struct {
	Type     string            `json:"type"`
	ID       string            `json:"id"`
	Shipment botstore.Shipment `json:"shipment"`
}
