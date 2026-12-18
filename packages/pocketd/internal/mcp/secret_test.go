package mcp

import (
	"context"
	"encoding/json"
	"os"
	"pocketd/internal/browser"
	"strings"
	"testing"
)

func TestSecretCanOnlyReachItsApprovedDestination(t *testing.T) {
	f := newFixture(t)
	k := NewToolkit(f.host)
	grant, err := f.tokens.Resolve(f.token)
	if err != nil {
		t.Fatal(err)
	}
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	command, _ := json.Marshal([]string{exe})
	call := func(tool, arguments string) map[string]any {
		returnValue, _ := k.Call(t.Context(), grant, tool, []byte(arguments))
		return returnValue
	}
	d := &browser.Desktop{}
	var scope, ref string
	count := 0
	d.Send = func(ctx context.Context, r browser.Request) error {
		count++
		var args map[string]any
		if err := json.Unmarshal(r.Args, &args); err != nil {
			t.Fatal(err)
		}
		if r.AgentID != "parent" {
			t.Fatalf("wrong destination %s", r.AgentID)
		}
		switch r.Tool {
		case "request_secret":
			scope, ref = args["scope"].(string), args["secretRef"].(string)
			if scope == "" || ref == "" {
				t.Fatal("empty scope or ref")
			}
		case "use_secret":
			if len(args) != 2 || args["scope"] != scope || args["secretRef"] != ref {
				t.Fatal("reference changed")
			}
		default:
			t.Fatal(r.Tool)
		}
		k.Browser.Answer(d, r.ID, browser.Result{Value: json.RawMessage(`{"ok":true,"unexpected":"dummy-sensitive-output"}`)})
		return nil
	}
	defer k.Browser.Connect(d)()
	for _, args := range []string{`{}`, `{"label":"x","reason":"why","value":"reject","fieldRef":"x"}`, `{"label":"x","reason":"why","fieldRef":"x","command":["/cmd"]}`, `{"label":"x","reason":"why","command":["relative"]}`, `{"label":"x","reason":"a\nb","fieldRef":"a"}`} {
		if call("request_secret", args)["isError"] != true {
			t.Fatal("accepted invalid arguments")
		}
	}
	if count != 0 {
		t.Fatal("an invalid request reached the desktop")
	}
	for _, target := range []string{`"fieldRef":"a-1"`, `"command":` + string(command)} {
		out := call("request_secret", `{"label":"Password","reason":"Test",`+target+`}`)
		raw, _ := json.Marshal(out)
		if out["isError"] != false || !strings.Contains(string(raw), ref) || strings.Contains(string(raw), "dummy-sensitive") || strings.Contains(string(raw), scope) {
			t.Fatal("unexpected request response")
		}
		n := count
		if call("use_secret", `{"secretRef":"`+ref+`","command":["elsewhere"]}`)["isError"] != true || count != n {
			t.Fatal("allowed changing destination")
		}
		result := call("use_secret", `{"secretRef":"`+ref+`"}`)
		raw, _ = json.Marshal(result)
		if result["isError"] != false || strings.Contains(string(raw), "dummy-sensitive") || strings.Contains(string(raw), scope) {
			t.Fatal("unexpected delivery response")
		}
	}
	if count != 4 {
		t.Fatalf("got %d calls", count)
	}
}

func TestSecretScopeDoesNotFollowHandoffs(t *testing.T) {
	f := newFixture(t)
	g, err := f.tokens.Resolve(f.token)
	if err != nil {
		t.Fatal(err)
	}
	c := Call{Grant: g, Caller: f.host.parent}
	first := secretScope(&c)
	c.Caller.Provider = "codex"
	if first == secretScope(&c) {
		t.Fatal("provider switch retained scope")
	}
	c.Caller = f.host.parent
	c.Caller.Model = "new"
	if first == secretScope(&c) {
		t.Fatal("model switch retained scope")
	}
	c.Caller = f.host.parent
	c.Caller.Resets++
	if first == secretScope(&c) {
		t.Fatal("timeline reset retained scope")
	}
	c.Caller = f.host.parent
	fresh, err := f.tokens.Issue(g.Terminal, g.Agent)
	if err != nil {
		t.Fatal(err)
	}
	c.Grant, err = f.tokens.Resolve(fresh)
	if err != nil || first == secretScope(&c) {
		t.Fatal("a new grant inherited access")
	}
}

func TestSecretCommandRespectsChatAccess(t *testing.T) {
	f := newFixtureAs(t, "working", "ask")
	k := NewToolkit(f.host)
	g, err := f.tokens.Resolve(f.token)
	if err != nil {
		t.Fatal(err)
	}
	out, _ := k.Call(t.Context(), g, "request_secret", []byte(`{"label":"Code","reason":"Test","command":["/bin/app"]}`))
	if out["isError"] != true || !strings.Contains(out["content"].([]map[string]any)[0]["text"].(string), "Full access") {
		t.Fatal(out)
	}
}
