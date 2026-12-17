package acp

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/broker"
)

func TestEachACPFlavorOpensWithOnlyTheBotsInstructionsAndServers(t *testing.T) {
	for provider := range flavors {
		t.Run(provider, func(t *testing.T) {
			dir := t.TempDir()
			b := &Bot{Dir: dir, Instructions: "Your soul\nYour notes\n", Folders: []string{"/bot", "/group"}, Connectors: map[string]botstore.ConnectorConfig{
				"files":  {Command: "files"},
				"linear": {Type: "http", URL: "https://example.org", Headers: map[string]string{"Authorization": "Bearer bot"}},
				"stream": {Type: "sse", URL: "https://example.org/sse"},
			}}
			caps := `{"mcpCapabilities":{"http":true}}`
			const mcp = `"mcpServers":[{"name":"zoes","type":"http"},{"args":[],"command":"files","env":[],"name":"files"},{"headers":[{"name":"Authorization","value":"Bearer bot"}],"name":"linear","type":"http","url":"https://example.org"}]}`
			want := `{"cwd":"RUN",` + mcp
			file := filepath.Join(dir, "AGENTS.md")
			switch provider {
			case "opencode":
				file = filepath.Join(dir, ".config", "opencode", "AGENTS.md")
				want = `{"cwd":"/work",` + mcp
			case "antigravity":
				caps = `{"sessionCapabilities":{"additionalDirectories":{}},"mcpCapabilities":{"http":true},"_meta":{"antigravity":{"systemPrompt":{"append":true}}}}`
				want = `{"_meta":{"antigravity":{"systemPrompt":{"append":"Your soul\nYour notes\n"}}},"additionalDirectories":["/bot","/group","/work"],"cwd":"RUN",` + mcp
			}
			s, a, _, approvals := start(t, opts{provider: provider, bot: b, mcp: func() []any { return []any{map[string]string{"name": "zoes", "type": "http"}} }, answer: func(_ *agent, method string, _ json.RawMessage) string {
				if method == "initialize" {
					return `{"agentCapabilities":` + caps + `}`
				}
				return `{"sessionId":"s1"}`
			}})
			if err := s.Restart(""); err != nil {
				t.Fatal(err)
			}
			runDir, _ := json.Marshal(dir)
			for _, got := range a.called("session/new", 2) {
				if strings.Replace(got, string(runDir), `"RUN"`, 1) != want {
					t.Errorf("session/new %s, want %s", got, want)
				}
			}
			a.ask("41", "session/request_permission", hermesPermission)
			approvals.Resolve(asked(t, approvals).RequestID, broker.Answer{Decision: "deny"})
			if got := a.replied("41"); got != `{"outcome":{"optionId":"deny","outcome":"selected"}}` {
				t.Fatalf("permission: %s", got)
			}
			if provider == "fx" {
				equal(t, a.called("session/set_mode", 2), []string{`{"modeId":"ask","sessionId":"s1"}`, `{"modeId":"ask","sessionId":"s1"}`})
			}
			data, err := os.ReadFile(file)
			if provider == "antigravity" {
				if !os.IsNotExist(err) {
					t.Fatal("duplicated system prompt")
				}
			} else if err != nil || string(data) != b.Instructions {
				t.Errorf("AGENTS.md %q, %v", data, err)
			}
		})
	}
}

func TestACPLoadTakesAdvertisedRootsAndPromptAndKeepsStdioWithoutHTTP(t *testing.T) {
	b := &Bot{Dir: t.TempDir(), Instructions: "review", Folders: []string{"/bot", "/team"}, Connectors: map[string]botstore.ConnectorConfig{
		"files":  {Command: "server", Args: []string{"--read"}, Env: map[string]string{"TOKEN": "secret"}},
		"stream": {Type: "sse", URL: "https://example.org/sse"},
	}}
	_, a, sk, _ := start(t, opts{provider: "opencode", bot: b, saved: "s1", answer: func(_ *agent, method string, _ json.RawMessage) string {
		if method == "initialize" {
			return `{"agentCapabilities":{"sessionCapabilities":{"systemPrompt":{},"additionalDirectories":{}},"mcpCapabilities":{"sse":true}}}`
		}
		return `{}`
	}})
	sk.wait(t, "notice:OpenCode cannot connect to Zoes over HTTP. Bot tools and hand-offs are unavailable.")
	equal(t, a.called("session/load", 1), []string{`{"additionalDirectories":["/bot","/team"],"cwd":"/work","mcpServers":[{"args":["--read"],"command":"server","env":[{"name":"TOKEN","value":"secret"}],"name":"files"},{"headers":[],"name":"stream","type":"sse","url":"https://example.org/sse"}],"sessionId":"s1","systemPrompt":{"content":[{"text":"review","type":"text"}],"mode":"append"}}`})
}
