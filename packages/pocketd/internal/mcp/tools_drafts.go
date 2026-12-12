package mcp

import (
	"context"
	"errors"
	"strings"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

func init() { botToolLists = append(botToolLists, draftTools) }

// newBotProps are a proposed bot's fields.
const newBotProps = `"name":{"type":"string"},` +
	`"soul":{"type":"string","description":"The new bot's SOUL.md: who it is, its job, and how it works."},` +
	`"skills":{"type":"array","items":{"type":"object","required":["name","body"],"properties":{"name":{"type":"string","description":"Folder name: lower-case letters, digits and dashes."},"body":{"type":"string","description":"The skill's SKILL.md."}}}},` +
	`"connectors":{"type":"array","items":{"type":"string"},"description":"Names of the MCP servers it needs, such as Jira. Never a secret."}`

const draftNext = "Nothing exists until the owner accepts this proposal; they may edit or dismiss it, and it expires after 14 days. Tell the owner what you proposed and why, then go on with your work."

func draftTools() []Tool {
	return []Tool{
		{Name: "propose_bot", Group: "bots",
			Description: "Bots only. Propose a new bot to the owner: its name, soul, skills and the connectors it needs, and why. Makes a draft the owner edits and accepts; creates nothing and changes no permission.",
			Schema:      `{"type":"object","required":["name","soul","why"],"properties":{` + newBotProps + `,"why":{"type":"string","description":"Why the owner needs this bot, in a sentence or two."}}}`,
			Run:         proposeBot},
	}
}

func proposeBot(_ context.Context, c *Call) (any, error) {
	var p struct {
		botstore.BotDraft
		Why string `json:"why"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, bot, err := proposer(c, p.Why)
	if err != nil {
		return nil, err
	}
	d, err := s.ProposeBot(bot, p.BotDraft, p.Why, time.Now().UnixMilli())
	if err != nil {
		return nil, draftRefusal(err)
	}
	return draftReply(d), nil
}

// proposer is the store and the calling bot for a proposal, which must say why.
func proposer(c *Call, why string) (*botstore.Store, string, error) {
	s, err := botStore(c)
	if err != nil {
		return nil, "", err
	}
	bot, err := callerBot(c)
	if err != nil {
		return nil, "", err
	}
	if strings.TrimSpace(why) == "" {
		return nil, "", fail(orch.CodeInvalid, "Say why the owner needs this (why)")
	}
	return s, bot, nil
}

// draftReply is what the proposer learns: the draft's id and state, never its body back.
func draftReply(d botstore.Draft) map[string]any {
	return map[string]any{"draftId": d.ID, "status": d.Status,
		"expiresAt": time.UnixMilli(d.ExpiresAt).UTC().Format(time.RFC3339), "next": draftNext}
}

// draftRefusal is a refused proposal as the bot reads it: a member that is gone is not found, the rest invalid.
func draftRefusal(err error) error {
	if errors.Is(err, botstore.ErrUnknown) {
		return fail(orch.CodeNotFound, err.Error())
	}
	return fail(orch.CodeInvalid, err.Error())
}
