package wsserver

import (
	"encoding/json"
	"reflect"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/secrets"
)

// memSecrets is a secret store in memory.
type memSecrets map[string]string

func (m memSecrets) Get(item string) (string, error) {
	v, ok := m[item]
	if !ok {
		return "", secrets.ErrNotFound
	}
	return v, nil
}
func (m memSecrets) Set(item, v string) error { m[item] = v; return nil }
func (m memSecrets) Delete(item string) error { delete(m, item); return nil }
func (memSecrets) Encrypted() bool            { return true }

// withSecrets is newBotsHost with a secret store in memory.
func withSecrets(t *testing.T) (*botsHost, memSecrets) {
	t.Helper()
	keys := memSecrets{}
	h := newBotsHost(t, func(s *Server) { s.Secrets = keys })
	return h, keys
}

const linearConfig = `{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"{{secret:TOKEN}}"}}`

func set(name, config string, secrets map[string]string) map[string]any {
	m := map[string]any{"type": "bot.connector.set", "name": name, "config": json.RawMessage(config)}
	if secrets != nil {
		m["secrets"] = secrets
	}
	return m
}

func TestAConnectorKeepsItsSecretInTheStoreAndOnlyAMarkerInItsConfig(t *testing.T) {
	h, keys := withSecrets(t)
	b, err := h.store.CreateBot(botstore.Bot{Name: "SEO watcher"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	msg := set("linear", linearConfig, map[string]string{"TOKEN": "Bearer lin_123"})
	msg["botId"] = b.ID
	if m := h.ask("s1", msg); m["type"] != "ack" {
		t.Fatalf("set = %v", m)
	}
	cs, err := h.store.Connectors(b.ID)
	if err != nil || len(cs) != 1 || cs[0].Name != "linear" {
		t.Fatalf("connectors = %v, %v", cs, err)
	}
	if got := string(cs[0].Config); got != linearConfig {
		t.Fatalf("stored config = %s, want the markers only", got)
	}
	if keys[botstore.SecretItem(b.ID, "linear", "TOKEN")] != "Bearer lin_123" {
		t.Fatalf("secrets = %v", keys)
	}

	// The same connector with a new url and no secrets keeps its token.
	msg = set("linear", `{"type":"http","url":"https://mcp.linear.app/sse","headers":{"Authorization":"{{secret:TOKEN}}"}}`, nil)
	msg["botId"] = b.ID
	if m := h.ask("s2", msg); m["type"] != "ack" {
		t.Fatalf("second set = %v", m)
	}
	if keys[botstore.SecretItem(b.ID, "linear", "TOKEN")] != "Bearer lin_123" {
		t.Fatalf("a set with no secrets dropped the token: %v", keys)
	}

	// A config that no longer names TOKEN takes it out of the store.
	msg = set("linear", `{"type":"http","url":"https://mcp.linear.app/mcp"}`, nil)
	msg["botId"] = b.ID
	if m := h.ask("s3", msg); m["type"] != "ack" {
		t.Fatalf("third set = %v", m)
	}
	if len(keys) != 0 {
		t.Fatalf("a secret the config no longer names is still stored: %v", keys)
	}
}

func TestAConnectorThatWouldLeakOrNeverRunIsRefusedAndWritesNothing(t *testing.T) {
	h, keys := withSecrets(t)
	b, err := h.store.CreateBot(botstore.Bot{Name: "SEO watcher"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	for name, msg := range map[string]map[string]any{
		"pocketd's own name":        set("anywhere", `{"command":"npx"}`, nil),
		"a secret in the args":      set("x", `{"command":"npx","args":["--token={{secret:T}}"]}`, map[string]string{"T": "t"}),
		"a secret the config lacks": set("x", `{"command":"npx"}`, map[string]string{"T": "t"}),
	} {
		msg["botId"] = b.ID
		if m := h.ask("r-"+name, msg); m["type"] != "error" {
			t.Errorf("%s: reply %v, want an error", name, m)
		}
	}
	if cs, _ := h.store.Connectors(b.ID); len(cs) != 0 || len(keys) != 0 {
		t.Fatalf("a refused set wrote connectors %v, secrets %v", cs, keys)
	}
	msg := set("x", `{"command":"npx"}`, nil)
	msg["botId"] = "bot_gone"
	if m := h.ask("r-gone", msg); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("set on a missing bot = %v", m)
	}
}

func TestRemovingAConnectorRemovesItsSecretsAndTheBotListSaysSo(t *testing.T) {
	h, keys := withSecrets(t)
	b, err := h.store.CreateBot(botstore.Bot{Name: "SEO watcher"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	msg := set("linear", linearConfig, map[string]string{"TOKEN": "Bearer lin_123"})
	msg["botId"] = b.ID
	h.ask("s1", msg)
	names, err := h.store.ConnectorNames()
	if err != nil || !reflect.DeepEqual(botInfos([]botstore.Bot{b}, nil, names)[0].Connectors, []string{"linear"}) {
		t.Fatalf("bot.list connectors = %v, %v", names, err)
	}
	if m := h.ask("d1", map[string]any{"type": "bot.connector.delete", "botId": b.ID, "name": "linear"}); m["type"] != "ack" {
		t.Fatalf("delete = %v", m)
	}
	if cs, _ := h.store.Connectors(b.ID); len(cs) != 0 || len(keys) != 0 {
		t.Fatalf("after delete: connectors %v, secrets %v", cs, keys)
	}
	if m := h.ask("d2", map[string]any{"type": "bot.connector.delete", "botId": b.ID, "name": "linear"}); m["type"] != "error" || m["code"] == proto.CodeUnknownBot {
		t.Fatalf("deleting a connector twice = %v, want a plain error", m)
	}
}

func TestDeletingABotForgetsItsConnectorSecrets(t *testing.T) {
	h, keys := withSecrets(t)
	b, err := h.store.CreateBot(botstore.Bot{Name: "SEO watcher"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	msg := set("linear", linearConfig, map[string]string{"TOKEN": "Bearer lin_123"})
	msg["botId"] = b.ID
	h.ask("s1", msg)
	if m := h.ask("d1", map[string]any{"type": "bot.delete", "botId": b.ID}); m["type"] != "ack" {
		t.Fatalf("delete = %v", m)
	}
	if len(keys) != 0 {
		t.Fatalf("deleting the bot left its secrets: %v", keys)
	}
}
