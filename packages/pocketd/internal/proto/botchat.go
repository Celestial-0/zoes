package proto

// BotChat is one of a bot's Home chats in a bot.timeline page: where it starts, a "New chat" break goes. Item ids and
// seqs are its own.
type BotChat struct {
	AgentID   string `json:"agentId"`
	StartedAt int64  `json:"startedAt"`
	Items     []Item `json:"items"`
}

// BotTimeline answers bot.timeline: a page of the bot's chat across its Home chats, oldest first.
type BotTimeline struct {
	Type     string    `json:"type"`
	ID       string    `json:"id"`
	BotID    string    `json:"botId"`
	Chats    []BotChat `json:"chats"`
	HasOlder bool      `json:"hasOlder"`
}

func NewBotTimeline(id, botID string, chats []BotChat, hasOlder bool) BotTimeline {
	if chats == nil {
		chats = []BotChat{}
	}
	return BotTimeline{"bot.timeline", id, botID, chats, hasOlder}
}
