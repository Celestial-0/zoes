package mcp

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/statedb/dbtest"
)

// botStoreFixture gives the fixture's host a bot store holding one bot, PM, and returns both.
func botStoreFixture(t *testing.T, f *fixture) (*botstore.Store, botstore.Bot) {
	t.Helper()
	store := botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), filepath.Join(t.TempDir(), "state"), os.RemoveAll)
	pm, err := store.CreateBot(botstore.Bot{Name: "PM"}, []byte("soul of PM"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	f.host.bots = store
	return store, pm
}

// asBot makes the fixture's caller a chat run of bot.
func asBot(f *fixture, bot botstore.Bot) {
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_" + bot.ID, BotID: bot.ID, Kind: botstore.KindChat, Chain: []string{bot.ID}}})
}

// A bot tool list registered from init is served, reaches the store through the host, and refuses a caller that is no bot.
func TestABotToolListRegisteredFromInitIsServedAndReachesTheBotStore(t *testing.T) {
	saved := botToolLists
	t.Cleanup(func() { botToolLists = saved })
	botToolLists = append(botToolLists, func() []Tool {
		return []Tool{{Name: "test_whoami", Group: "bots", Schema: `{"type":"object"}`,
			Run: func(_ context.Context, c *Call) (any, error) {
				s, err := botStore(c)
				if err != nil {
					return nil, err
				}
				id, err := callerBot(c)
				if err != nil {
					return nil, err
				}
				b, err := s.Bot(id)
				if err != nil {
					return nil, err
				}
				return map[string]any{"name": b.Name}, nil
			}}}
	})
	f := newFixture(t)

	if sc, isErr := f.call(t, "test_whoami", `{}`); !isErr || errorCode(sc) != orch.CodeUnavailable {
		t.Fatalf("with no bot store = %v (error %v), want %s", sc, isErr, orch.CodeUnavailable)
	}
	_, pm := botStoreFixture(t, f)
	if sc, isErr := f.call(t, "test_whoami", `{}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("a session that is no bot = %v (error %v), want %s", sc, isErr, orch.CodeForbidden)
	}
	asBot(f, pm)
	if got := f.ok(t, "test_whoami", `{}`)["name"]; got != "PM" {
		t.Fatalf("name = %v, want PM", got)
	}
}
