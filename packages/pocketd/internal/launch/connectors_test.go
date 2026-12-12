package launch

import (
	"encoding/json"
	"reflect"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/secrets"
)

// mapSecrets is a secret store in memory.
type mapSecrets map[string]string

func (m mapSecrets) Get(item string) (string, error) {
	if v, ok := m[item]; ok {
		return v, nil
	}
	return "", secrets.ErrNotFound
}
func (m mapSecrets) Set(item, v string) error { m[item] = v; return nil }
func (m mapSecrets) Delete(item string) error { delete(m, item); return nil }
func (mapSecrets) Encrypted() bool            { return true }

func TestABotRunGetsItsOwnConnectorsWithTheirSecretsFilled(t *testing.T) {
	b, s := storeBots(t)
	seo := mustBot(t, s, botstore.Bot{Name: "SEO watcher", Access: "full"})
	writer := mustBot(t, s, botstore.Bot{Name: "Writer", Access: "full"})
	b.Secrets = mapSecrets{botstore.SecretItem(seo.ID, "linear", "TOKEN"): "lin_123"}
	for _, c := range []botstore.Connector{
		{Name: "linear", Config: json.RawMessage(`{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"Bearer {{secret:TOKEN}}"}}`)},
		{Name: "search", Config: json.RawMessage(`{"command":"npx","env":{"GSC_KEY":"{{secret:KEY}}"}}`)},
	} {
		if err := s.SetConnector(seo.ID, c); err != nil {
			t.Fatal(err)
		}
	}
	_, run := launched(t, b, s, &bots.Bot{ID: seo.ID}, "full")
	got, _ := json.Marshal(b.Servers(&bots.Bot{ID: seo.ID, Run: run.ID}))
	if string(got) != `{"linear":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"Bearer lin_123"}}}` {
		t.Fatalf("servers = %s; want linear filled and search left out (no KEY)", got)
	}
	_, other := launched(t, b, s, &bots.Bot{ID: writer.ID}, "full")
	if got := b.Servers(&bots.Bot{ID: writer.ID, Run: other.ID}); got == nil || len(got) != 0 {
		t.Fatalf("a bot with no connectors = %v; want an empty, non-nil set (strict, anywhere only)", got)
	}
	if got := b.Servers(&bots.Bot{ID: seo.ID, Run: "run_gone"}); got == nil || len(got) != 0 {
		t.Fatalf("a run pocketd can't find = %v; want an empty, non-nil set", got)
	}
	if got := b.Servers(nil); got != nil {
		t.Fatalf("no bot = %v; want nil (not strict)", got)
	}
	if !reflect.DeepEqual(b.Secrets.(mapSecrets)[botstore.SecretItem(seo.ID, "linear", "TOKEN")], "lin_123") {
		t.Fatal("rendering changed the secret store")
	}
}
