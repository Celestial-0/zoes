package daemon

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/agent"
	"pocketd/internal/codex"
	"pocketd/internal/codex/codextest"
	"pocketd/internal/hub"
	"pocketd/internal/proto"
)

func TestSlashCommandSplitsANameFromItsArgButNotAPath(t *testing.T) {
	cases := []struct {
		text, name, arg string
		ok              bool
	}{
		{"/goal", "goal", "", true},
		{"/goal  tests pass ", "goal", "tests pass", true},
		{"/goal pause", "goal", "pause", true},
		{"/review-pr 12", "review-pr", "12", true},
		{"/tmp/x is gone", "", "", false},
		{"/ goal", "", "", false},
		{"goal", "", "", false},
		{"/goal\nmore", "goal", "more", true},
		{"/etc.conf", "", "", false},
	}
	for _, c := range cases {
		name, arg, ok := slashCommand(c.text)
		if name != c.name || arg != c.arg || ok != c.ok {
			t.Errorf("%q: got %q %q %v", c.text, name, arg, ok)
		}
	}
}

func TestAnAccessSwitchSetsWhatItsLaunchConfigSets(t *testing.T) {
	for access, want := range map[string][3]string{
		"ask":   {"readOnly", "on-request", "user"},
		"edits": {"workspaceWrite", "on-request", "user"},
		"auto":  {"workspaceWrite", "on-request", "auto_review"},
		"full":  {"dangerFullAccess", "never", "user"},
	} {
		s := accessSettings(access)
		if got := [3]string{s["sandboxPolicy"].(map[string]any)["type"].(string), s["approvalPolicy"].(string), s["approvalsReviewer"].(string)}; got != want {
			t.Errorf("%s: got %v", access, got)
		}
	}
}

func TestCodexMcpStatusReadsInTheWiresTermsWithItsNextPage(t *testing.T) {
	got, next := codexMcp(json.RawMessage(`{"data":[
		{"name":"fff","runtimeStatus":"connected","authStatus":"unsupported"},
		{"name":"atlassian","runtimeStatus":"authenticationRequired","authStatus":"notLoggedIn"},
		{"name":"code-review","runtimeStatus":"disabled","pluginId":"code-review@openai-bundled"},
		{"name":"slow","runtimeStatus":"starting"},
		{"name":"stopped","runtimeStatus":"cancelled"},
		{"name":"broken","runtimeStatus":"failed","toolsError":"MCP startup failed: No such file or directory (os error 2)"},
		{"name":"cold","runtimeStatus":null,"authStatus":"notLoggedIn"},
		{"name":"idle","runtimeStatus":null,"authStatus":"oAuth"}],"nextCursor":"c2"}`))
	want := []proto.McpServer{
		{Name: "fff", Status: "connected"},
		{Name: "atlassian", Status: "needsAuth"},
		{Name: "code-review", Status: "disabled", Scope: "plugin"},
		{Name: "slow", Status: "pending"},
		{Name: "stopped", Status: "failed"},
		{Name: "broken", Status: "failed", Error: "MCP startup failed: No such file or directory (os error 2)"},
		{Name: "cold", Status: "needsAuth"},
		{Name: "idle", Status: "pending"},
	}
	if !reflect.DeepEqual(got, want) || next != "c2" {
		t.Fatalf("%+v %q", got, next)
	}
}

func TestOnlyACodexGoalThatReadsPausesOrClearsStartsNoTurn(t *testing.T) {
	for text, want := range map[string]bool{"/goal": true, " /goal pause": true, "/goal clear": true, "/goal resume": false, "/goal ship it": false, "/review": false, "goal pause": false} {
		var d agent.Driver = codexChatDriver{}
		if got := d.(agent.Turnless).Turnless(text); got != want {
			t.Errorf("%q: %v", text, got)
		}
	}
}

func TestEnablingACodexMcpServerWritesItsOwningFileBeforeReloading(t *testing.T) {
	for _, source := range []struct {
		name     string
		metadata map[string]any
		file     string
	}{
		{"user", map[string]any{"type": "user", "file": "/home/config.toml"}, "/home/config.toml"},
		{"project", map[string]any{"type": "project", "dotCodexFolder": "/project/.codex"}, "/project/.codex/config.toml"},
	} {
		for _, failure := range []string{"", "config/read", "config/value/write", "config/mcpServer/reload", "configLayerReadonly"} {
			t.Run(source.name+"/"+failure, func(t *testing.T) {
				dir, err := os.MkdirTemp("", "cx")
				if err != nil {
					t.Fatal(err)
				}
				t.Cleanup(func() { os.RemoveAll(dir) })
				methods := make(chan string, 3)
				srv := codextest.Start(t, filepath.Join(dir, "s.sock"), func(method string, params json.RawMessage) (any, string) {
					if method == "initialize" || method == "initialized" {
						return map[string]any{}, ""
					}
					methods <- method
					if method == failure {
						return nil, "config is read only"
					}
					if failure == "configLayerReadonly" && method == "config/value/write" {
						return nil, "Only writes to the user config are allowed"
					}
					switch method {
					case "config/read":
						var got map[string]any
						json.Unmarshal(params, &got)
						if !reflect.DeepEqual(got, map[string]any{"cwd": "/project", "includeLayers": true}) {
							t.Errorf("read: %s", params)
						}
						return map[string]any{"origins": map[string]any{`mcp_servers.a.b"c.enabled`: map[string]any{"name": source.metadata, "version": "v1"}}}, ""
					case "config/value/write":
						var got map[string]any
						if err := json.Unmarshal(params, &got); err != nil {
							t.Error(err)
						}
						want := map[string]any{"keyPath": `mcp_servers."a.b\"c".enabled`, "value": true, "mergeStrategy": "upsert", "filePath": source.file, "expectedVersion": "v1"}
						if !reflect.DeepEqual(got, want) {
							t.Errorf("write: %s", params)
						}
					}
					return map[string]any{}, ""
				})
				c, err := codex.Dial(context.Background(), srv.Sock, nil)
				if err != nil {
					t.Fatal(err)
				}
				t.Cleanup(c.Close)
				a := agent.NewRegistry(hub.New()).Add("a", "/project", "codex", nil)
				x := &codexChat{c: c, pr: &presence{ctx: context.Background(), a: a}}
				url, err := x.mcpAct("enable", `a.b"c`)
				wantError := "config is read only"
				if failure == "configLayerReadonly" {
					wantError = "Only writes to the user config are allowed"
				}
				if url != "" || (failure == "" && err != nil) || (failure != "" && (err == nil || !strings.Contains(err.Error(), wantError))) {
					t.Fatalf("enable: %q, %v", url, err)
				}
				want := []string{"config/read", "config/value/write", "config/mcpServer/reload"}
				if failure == "configLayerReadonly" {
					want = want[:2]
				}
				if i := slices.Index(want, failure); i >= 0 {
					want = want[:i+1]
				}
				var got []string
				for len(methods) > 0 {
					got = append(got, <-methods)
				}
				if !slices.Equal(got, want) {
					t.Fatalf("calls: %v", got)
				}
			})
		}
	}
}

// A prompt that codex refuses ends the turn it began as failed.
func TestACodexPromptMakesItsChatWorkBeforeCodexSaysSo(t *testing.T) {
	for _, failure := range []string{"", "turn/start"} {
		t.Run("fails "+failure, func(t *testing.T) {
			dir, err := os.MkdirTemp("", "cx")
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { os.RemoveAll(dir) })
			srv := codextest.Start(t, filepath.Join(dir, "s.sock"), func(method string, params json.RawMessage) (any, string) {
				if method == failure {
					return nil, "no thread"
				}
				return map[string]any{}, ""
			})
			c, err := codex.Dial(context.Background(), srv.Sock, nil)
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(c.Close)
			a := agent.NewRegistry(hub.New()).Add("a", "/project", "codex", nil)
			a.Working()
			a.TurnEnded(true)
			ended, starts := a.Turn(), a.Starts()
			x := &codexChat{c: c, pr: &presence{ctx: context.Background(), a: a}}
			err = x.prompt("hello")
			want := "working"
			if failure != "" {
				want = ended
			}
			if got := a.Turn(); got != want || a.Starts() != starts+1 || a.Summary().Failed != (failure != "") || (err != nil) != (failure != "") {
				t.Fatalf("turn %q, starts %d, failed %t, err %v; want %q, %d", got, a.Starts(), a.Summary().Failed, err, want, starts+1)
			}
		})
	}
}
