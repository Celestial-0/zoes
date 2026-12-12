package launch

import (
	"errors"
	"log"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
)

var errNoSecrets = errors.New("no secret store")

// Servers are the MCP servers b's run starts with, beside anywhere: its bot's connectors with their secrets filled.
// nil is no bot. A bot always gets a non-nil set, empty when pocketd can't read its connectors: it then runs with
// anywhere only, never with the owner's own servers.
func (bs Bots) Servers(b *bots.Bot) map[string]any {
	if b == nil {
		return nil
	}
	if bs.Store == nil {
		return map[string]any{}
	}
	run, err := bs.Store.Run(b.Run)
	if err != nil {
		return map[string]any{}
	}
	cs, err := bs.Store.Connectors(run.BotID)
	if err != nil {
		log.Printf("connectors: %s: %v", run.BotID, err)
		return map[string]any{}
	}
	get := func(item string) (string, error) {
		if bs.Secrets == nil {
			return "", errNoSecrets
		}
		return bs.Secrets.Get(item)
	}
	servers, skipped := botstore.RenderConnectors(run.BotID, cs, get)
	for _, name := range skipped {
		log.Printf("connectors: %s starts without %s: a secret it names isn't set", run.BotID, name)
	}
	return servers
}
