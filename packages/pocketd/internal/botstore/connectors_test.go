package botstore

import (
	"encoding/json"
	"errors"
	"reflect"
	"testing"
)

const linear = `{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"Bearer {{secret:TOKEN}}"}}`
const search = `{"command":"npx","args":["-y","search-console-mcp"],"env":{"GSC_KEY":"{{secret:KEY}}","REGION":"eu"}}`

func connectorNames(cs []Connector) []string {
	out := []string{}
	for _, c := range cs {
		out = append(out, c.Name)
	}
	return out
}

func TestABotsConnectorsKeepTheirOrderAndGoWithTheBot(t *testing.T) {
	f := newStore(t)
	seo := f.bot(t, Bot{Name: "SEO watcher"})
	other := f.bot(t, Bot{Name: "Writer"})
	for _, c := range []Connector{{"linear", json.RawMessage(linear)}, {"search", json.RawMessage(search)}} {
		if err := f.s.SetConnector(seo.ID, c); err != nil {
			t.Fatal(err)
		}
	}
	moved := `{"type":"http","url":"https://mcp.linear.app/v2/mcp"}`
	if err := f.s.SetConnector(seo.ID, Connector{"linear", json.RawMessage(moved)}); err != nil {
		t.Fatal(err)
	}
	cs, err := f.s.Connectors(seo.ID)
	if err != nil || !reflect.DeepEqual(connectorNames(cs), []string{"linear", "search"}) || string(cs[0].Config) != moved {
		t.Fatalf("Connectors = %+v, %v; want linear (replaced in place) then search", cs, err)
	}
	all, err := f.s.ConnectorNames()
	if err != nil || !reflect.DeepEqual(all, map[string][]string{seo.ID: {"linear", "search"}}) {
		t.Fatalf("ConnectorNames = %v, %v", all, err)
	}
	if err := f.s.DeleteConnector(other.ID, "linear"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("deleting another bot's connector = %v, want ErrUnknown", err)
	}
	if err := f.s.SetConnector("bot_nobody", Connector{"linear", json.RawMessage(linear)}); !errors.Is(err, ErrUnknown) {
		t.Fatalf("a connector for no bot = %v, want ErrUnknown", err)
	}
	if err := f.s.DeleteConnector(seo.ID, "search"); err != nil {
		t.Fatal(err)
	}
	if err := f.s.DeleteBot(seo.ID); err != nil {
		t.Fatal(err)
	}
	var left int
	if err := f.db.QueryRow(`SELECT COUNT(*) FROM bot_connectors`).Scan(&left); err != nil || left != 0 {
		t.Fatalf("%d connector rows outlive their bot (%v)", left, err)
	}
}

func TestAConnectorNeverPutsASecretWhereItWouldShow(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "SEO watcher"})
	bad := map[string]Connector{
		"pocketd's own name":      {"Anywhere", json.RawMessage(linear)},
		"the direct server":       {"anywhere-direct", json.RawMessage(linear)},
		"a name with a space":     {"my server", json.RawMessage(linear)},
		"not an object":           {"x", json.RawMessage(`["npx"]`)},
		"stdio with no command":   {"x", json.RawMessage(`{"type":"stdio","args":["a"]}`)},
		"http with no url":        {"x", json.RawMessage(`{"type":"http"}`)},
		"a url that is no url":    {"x", json.RawMessage(`{"type":"sse","url":"file:///etc/passwd"}`)},
		"an unknown type":         {"x", json.RawMessage(`{"type":"ws","url":"https://a"}`)},
		"an unknown key":          {"x", json.RawMessage(`{"command":"npx","cwd":"/"}`)},
		"a secret in args":        {"x", json.RawMessage(`{"command":"npx","args":["--token={{secret:T}}"]}`)},
		"a secret in the url":     {"x", json.RawMessage(`{"type":"http","url":"https://a/?k={{secret:T}}"}`)},
		"a secret in command":     {"x", json.RawMessage(`{"command":"{{secret:T}}"}`)},
		"a secret sent over http": {"x", json.RawMessage(`{"type":"http","url":"http://mcp.example.com/mcp","headers":{"Authorization":"Bearer {{secret:T}}"}}`)},
		"a marker with no key":    {"x", json.RawMessage(`{"command":"npx","env":{"A":"{{secret:}}"}}`)},
		"env that is not text":    {"x", json.RawMessage(`{"command":"npx","env":{"A":1}}`)},
		"headers that are a list": {"x", json.RawMessage(`{"type":"http","url":"https://a","headers":["A"]}`)},
	}
	for name, c := range bad {
		if err := f.s.SetConnector(b.ID, c); err == nil {
			t.Errorf("%s: saved, want refused", name)
		}
	}
	for i := range 20 {
		if err := f.s.SetConnector(b.ID, Connector{Name: "s" + string(rune('a'+i)), Config: json.RawMessage(`{"command":"npx"}`)}); err != nil {
			t.Fatal(err)
		}
	}
	if err := f.s.SetConnector(b.ID, Connector{"one-too-many", json.RawMessage(`{"command":"npx"}`)}); err == nil {
		t.Error("a 21st connector was saved")
	}
	if got := SecretKeys(json.RawMessage(search)); !reflect.DeepEqual(got, []string{"KEY"}) {
		t.Errorf("SecretKeys = %v, want [KEY]", got)
	}
}

func TestAConnectorOnThisComputerMaySendASecretOverHTTP(t *testing.T) {
	for _, url := range []string{"http://localhost:8080/mcp", "http://127.0.0.1/mcp", "http://[::1]:9/mcp"} {
		c := Connector{"x", json.RawMessage(`{"type":"http","url":"` + url + `","headers":{"Authorization":"Bearer {{secret:T}}"}}`)}
		if err := CheckConnector(c); err != nil {
			t.Errorf("%s: %v", url, err)
		}
	}
	plain := Connector{"x", json.RawMessage(`{"type":"http","url":"http://mcp.example.com/mcp"}`)}
	if err := CheckConnector(plain); err != nil {
		t.Errorf("an http server with no secret: %v", err)
	}
}

func TestSecretKeysFindAMarkerWrittenWithJSONEscapes(t *testing.T) {
	config := json.RawMessage(`{"command":"npx","env":{"TOKEN":"\u007b\u007bsecret:TOKEN}}"}}`)
	if err := CheckConnector(Connector{"x", config}); err != nil {
		t.Fatal(err)
	}
	if got := SecretKeys(config); !reflect.DeepEqual(got, []string{"TOKEN"}) {
		t.Fatalf("SecretKeys = %v, want [TOKEN]", got)
	}
}

func TestRenderingFillsEachSecretAndLeavesOutAConnectorMissingOne(t *testing.T) {
	secrets := map[string]string{SecretItem("bot_a", "linear", "TOKEN"): "lin_123"}
	lookup := func(item string) (string, error) {
		if v, ok := secrets[item]; ok {
			return v, nil
		}
		return "", errors.New("not found")
	}
	servers, skipped := RenderConnectors("bot_a", []Connector{
		{"linear", json.RawMessage(linear)},
		{"search", json.RawMessage(search)},
		{"files", json.RawMessage(`{"command":"npx","args":["fs-mcp"]}`)},
	}, lookup)
	if !reflect.DeepEqual(skipped, []string{"search"}) {
		t.Fatalf("skipped = %v, want [search] (its KEY was never set)", skipped)
	}
	got, _ := json.Marshal(servers)
	// Map keys sort; an entry's fields keep entry's order (type, command, args, env, url, headers).
	want := `{"files":{"command":"npx","args":["fs-mcp"]},"linear":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"Bearer lin_123"}}}`
	if string(got) != want {
		t.Fatalf("servers = %s\nwant      %s", got, want)
	}
}
