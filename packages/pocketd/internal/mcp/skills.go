package mcp

import (
	"context"
	"encoding/json"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

// propose_skill is a bot-only tool: it registers with the other bot tools, never in allTools' groups.
func init() { botToolLists = append(botToolLists, skillTools) }

func skillTools() []Tool {
	return []Tool{{Name: "propose_skill", Group: "bots",
		Description: "Bots only. Propose a skill for yourself: a SKILL.md your owner reviews, may edit, and approves before any later run of yours is given it. " +
			"It is kept as a draft, never as a file you can read; you get its id back. Tell your owner it waits for their approval.",
		Schema: `{"type":"object","required":["name","body","why"],"properties":{` +
			`"name":{"type":"string","pattern":"^[a-z0-9][a-z0-9-]{0,62}$","description":"The skill's folder name: lowercase letters, digits and dashes."},` +
			`"body":{"type":"string","description":"The SKILL.md: when to use it and the steps. Front matter (name, description) is optional; without it, why becomes the description."},` +
			`"why":{"type":"string","description":"One line for your owner: what the skill is for and what asked for it."}}}`,
		Run: proposeSkill}}
}

// proposeSkill saves the calling bot's skill as a draft for the owner. The reply names the draft, never its body:
// a later run must not find the draft before the owner approves it.
func proposeSkill(_ context.Context, c *Call) (any, error) {
	var d botstore.SkillDraft
	if err := c.args(&d); err != nil {
		return nil, err
	}
	bot, err := callerBot(c)
	if err != nil {
		return nil, err
	}
	store, err := botStore(c)
	if err != nil {
		return nil, err
	}
	if err := botstore.CheckSkill(d); err != nil {
		return nil, fail(orch.CodeInvalid, err.Error())
	}
	body, err := json.Marshal(d)
	if err != nil {
		return nil, err
	}
	draft, err := store.Propose(bot, botstore.DraftSkill, body, d.Why, time.Now().UnixMilli())
	if err != nil {
		return nil, err
	}
	return map[string]any{"draftId": draft.ID, "status": draft.Status,
		"next": "Tell your owner the skill waits for their approval. No run of yours is given it before then."}, nil
}
