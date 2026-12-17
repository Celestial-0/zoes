package mcp

import (
	"context"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

func init() { botToolLists = append(botToolLists, rosterTools) }

func rosterTools() []Tool {
	return []Tool{
		{Name: "list_bots", Group: "bots",
			Description: "Bots only. Every bot on this host: its name, which delegate_task takes in bot, and the first paragraph of its soul, which says what it is for. Ask it before handing work on; a bot made since your chat started shows here.",
			Schema:      `{"type":"object","properties":{}}`,
			Run:         listBots},
		{Name: "new_chat", Group: "bots",
			Description: "Bots only, from your own Home chat. Start fresh when the owner asks you to: this chat ends after your current turn and a new one starts, which reads your soul and MEMORY.md again. Save what you must keep with remember first.",
			Schema:      `{"type":"object","properties":{}}`,
			Run:         newChat},
	}
}

// botAbout is one bot as list_bots shows it.
type botAbout struct {
	Name  string `json:"name"`
	About string `json:"about"`
}

func listBots(_ context.Context, c *Call) (any, error) {
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	if _, err := callerBot(c); err != nil {
		return nil, err
	}
	all, err := s.Bots()
	if err != nil {
		return nil, err
	}
	out := make([]botAbout, 0, len(all))
	for _, b := range all {
		soul, err := s.ReadBotFile(b.ID, "SOUL.md")
		if err != nil {
			return nil, err
		}
		out = append(out, botAbout{Name: b.Name, About: bots.About(soul.Content)})
	}
	return map[string]any{"bots": out}, nil
}

// newChat ends the calling bot's Home chat once its turn is over. Only that chat may: a worker, a hand-off run or
// any other chat of the bot is refused, so no session ends one it doesn't own.
func newChat(ctx context.Context, c *Call) (any, error) {
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	var hop orch.Hop
	if e := c.Host.Engine(); e != nil && e.Bots != nil {
		hop = e.Bots(c.Caller.ID, "")
	}
	if hop.Caller == nil || hop.Caller.BotID == "" {
		return nil, fail(orch.CodeForbidden, "Only a bot can call this tool, and this session runs as none")
	}
	bot, err := s.Bot(hop.Caller.BotID)
	if err != nil {
		return nil, fail(orch.CodeNotFound, "Your bot is gone")
	}
	terminal := c.Grant.Terminal
	if terminal == "" {
		terminal = c.Caller.TerminalID
	}
	if hop.Caller.Kind != botstore.KindChat || bot.Terminal == "" || terminal != bot.Terminal {
		return nil, fail(orch.CodeForbidden, "Only your Home chat starts fresh: ask the owner there")
	}
	if err := c.Host.EndHome(ctx, bot.ID); err != nil {
		return nil, err
	}
	return map[string]any{"ending": true,
		"next": "This chat ends after this turn and a new one starts that reads your soul and MEMORY.md again. Say goodbye to the owner in one line now, and do no more work in this chat."}, nil
}
