package mcp

import (
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

// botToolLists are the tools only bots call (proposals, skills, setup). Each file that adds some registers its
// list here from init, so each part of the bot tools lives in a file of its own.
var botToolLists []func() []Tool

func botTools() []Tool {
	var all []Tool
	for _, list := range botToolLists {
		all = append(all, list()...)
	}
	return all
}

// botStore is the store a bot tool reads and writes; a host with no bots refuses the call.
func botStore(c *Call) (*botstore.Store, error) {
	if s := c.Host.BotStore(); s != nil {
		return s, nil
	}
	return nil, fail(orch.CodeUnavailable, "This host keeps no bots")
}

// callerBot is the id of the bot the calling session runs as. A session that is no bot, or one shown as a bot
// whose run can't be found, is refused: these tools act only for the bot that calls them.
func callerBot(c *Call) (string, error) {
	var hop orch.Hop
	if e := c.Host.Engine(); e != nil && e.Bots != nil {
		hop = e.Bots(c.Caller.ID, "")
	}
	if hop.Caller == nil || hop.Caller.BotID == "" {
		return "", fail(orch.CodeForbidden, "Only a bot can call this tool, and this session runs as none")
	}
	return hop.Caller.BotID, nil
}
