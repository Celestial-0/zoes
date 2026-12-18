package mcp

import (
	"context"
	"encoding/json"
	"testing"

	"pocketd/internal/browser"
)

func TestBrowserUsesOnlyTheCallingSessionAndValidatedCommands(t *testing.T) {
	f := newFixture(t)
	k := NewToolkit(f.host)
	if got := len(k.search("browser")); got < 8 {
		t.Fatalf("found only %d tools", got)
	}
	_, changed := k.Call(t.Context(), Grant{Terminal: "t-parent"}, "tool_search", json.RawMessage(`{"query":"browser"}`))
	if changed {
		t.Fatal("searching for a listed browser tool changed the tool list")
	}
	var calls int
	d := &browser.Desktop{}
	d.Send = func(ctx context.Context, r browser.Request) error {
		calls++
		if r.AgentID != "parent" || r.Type != "browser.request" || r.Tool != "browser_open" {
			t.Fatalf("wrong route: %+v", r)
		}
		k.Browser.Answer(d, r.ID, browser.Result{Value: json.RawMessage(`{"opened":true}`)})
		return nil
	}
	defer k.Browser.Connect(d)()
	call := func(name, args string) bool {
		res, _ := k.Call(t.Context(), Grant{Terminal: "t-parent"}, "browser_"+name, json.RawMessage(args))
		return res["isError"] == false
	}
	for _, tc := range [][2]string{
		{"open", `{"url":"file:///etc/passwd"}`}, {"open", `{"url":"javascript:alert(1)"}`}, {"open", `{"url":"https://user:password@localhost/"}`},
		{"open", `{"url":"http://localhost/","agentId":"other"}`}, {"act", `{"action":"eval","value":"document.cookie"}`}, {"act", `{"action":"click","selector":"a","ref":"1"}`},
		{"resize", `{"width":99999,"height":12}`}, {"screenshot", `{"path":"/tmp/arbitrary"}`}, {"record", `{"action":"wait"}`},
	} {
		if call(tc[0], tc[1]) {
			t.Errorf("accepted %s %s", tc[0], tc[1])
		}
	}
	if !call("open", `{"url":"http://localhost:5173/"}`) || calls != 1 {
		t.Fatalf("desktop got %d calls", calls)
	}
}
