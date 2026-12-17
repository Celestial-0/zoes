package mcp

import (
	"context"
	"errors"
	"log"
	"strings"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

func init() { botToolLists = append(botToolLists, createBotTools) }

const createBotNext = "It exists now and has your message; it greets the owner in its own chat, which doesn't show your message. Any skills you gave it wait for the owner's approval. Tell the owner in one line that you made it, then go on with your work."

// createBotStalled is createBotNext for a bot whose first turn didn't start: it starts when the owner opens the bot.
const createBotStalled = "It exists now, but its first turn didn't start; it starts when the owner opens it. Don't create it again. Any skills you gave it wait for the owner's approval. Tell the owner in one line that you made it and to open it, then go on with your work."

func createBotTools() []Tool {
	return []Tool{
		{Name: "create_bot", Group: "bots",
			Description: "Bots only. Create a new bot when the owner asks for one: its name, its SOUL.md, any skills, and the first message you send it. The bot exists at once, on your harness, and its first turn reads your message, which its own chat doesn't show, then greets the owner there. Its skills wait for the owner's approval. Changes no permission.",
			Schema: `{"type":"object","required":["name","soul","firstMessage"],"properties":{"name":{"type":"string"},` +
				`"soul":{"type":"string","description":"The new bot's SOUL.md: who it is, its job, and how it works."},` +
				`"skills":{"type":"array","items":{"type":"object","required":["name","body"],"properties":{"name":{"type":"string","description":"Folder name: lower-case letters, digits and dashes."},"body":{"type":"string","description":"The skill's SKILL.md."}}}},` +
				`"firstMessage":{"type":"string","description":"What it does on its first turn, as you'd brief a teammate: how to introduce itself to the owner, in which language, and what to ask them first."}}}`,
			Run: createBot},
	}
}

func createBot(_ context.Context, c *Call) (any, error) {
	var p struct {
		Name         string                `json:"name"`
		Soul         string                `json:"soul"`
		FirstMessage string                `json:"firstMessage"`
		Skills       []botstore.SkillDraft `json:"skills"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	if strings.TrimSpace(p.Name) == "" || strings.TrimSpace(p.Soul) == "" || strings.TrimSpace(p.FirstMessage) == "" {
		return nil, fail(orch.CodeInvalid, "A new bot needs a name, a soul and a first message")
	}
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	id, err := callerBot(c)
	if err != nil {
		return nil, err
	}
	maker, err := s.Bot(id)
	if err != nil {
		return nil, err
	}
	b := botstore.Bot{Name: strings.TrimSpace(p.Name), Agent: maker.Agent, FirstRun: true,
		Brief: proto.BotBrief(maker.Name, strings.TrimSpace(p.FirstMessage))}
	made, err := s.CreateBotFromBot(b, p.Soul, p.Skills, time.Now().UnixMilli())
	if errors.Is(err, botstore.ErrNameTaken) {
		return nil, fail(orch.CodeInvalid, "A bot named "+b.Name+" already exists")
	}
	if err != nil {
		return nil, fail(orch.CodeInvalid, err.Error())
	}
	next := createBotNext
	// The bot is made either way: an error here would have the caller make it again.
	if err := c.Host.KickoffBot(made.ID); err != nil {
		log.Printf("mcp: kicking off %s: %v", made.ID, err)
		next = createBotStalled
	}
	return map[string]any{"botId": made.ID, "name": made.Name, "next": next}, nil
}
