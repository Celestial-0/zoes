//go:build unix

package e2e

import (
	"bytes"
	"encoding/json"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// zoesOf is the MCP server the Claude chat in terminal was launched with: its URL and Authorization header.
func zoesOf(t *testing.T, h *Harness, terminal string) (url, auth string) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join(h.Home, "state", "mcp", terminal+".json"))
	if err != nil {
		t.Fatal(err)
	}
	var cfg struct {
		McpServers map[string]struct {
			URL     string            `json:"url"`
			Headers map[string]string `json:"headers"`
		} `json:"mcpServers"`
	}
	json.Unmarshal(raw, &cfg)
	s := cfg.McpServers["zoes"]
	return s.URL, s.Headers["Authorization"]
}

func toolsListStatus(t *testing.T, url, auth string) int {
	t.Helper()
	req, _ := http.NewRequest(http.MethodPost, url, bytes.NewBufferString(`{"jsonrpc":"2.0","id":1,"method":"tools/list"}`))
	req.Header.Set("Content-Type", "application/json")
	if auth != "" {
		req.Header.Set("Authorization", auth)
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	return resp.StatusCode
}

func saysAbout(agentID string, parts ...string) func(Message) bool {
	return func(m Message) bool {
		if m.Type != "agent.stream" || m.AgentID != agentID || m.Item.Kind != "assistant" {
			return false
		}
		for _, p := range parts {
			if !strings.Contains(m.Item.Text, p) {
				return false
			}
		}
		return true
	}
}

func childOf(phone *Phone, parent string) Message {
	return phone.WaitFor("the child", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.Parent == parent && m.Agent.Relationship == "subagent"
	})
}

func TestAClaudeParentDelegatesToACodexChildAndIsWokenWithItsResult(t *testing.T) {
	h, phone, _, parent := chatClaude(t)
	phone.Prompt(parent, `mcp delegate_task {"task":"write the tests","title":"Tests","target":{"agent":"codex"}}`)

	child := childOf(phone, parent).Agent
	h.WaitScreen(child.TerminalID, "fake codex ready app-server")
	task := settledAndWoken(h, phone, parent, "completed")
	if task.ChildID != child.ID || task.Agent != "codex" || task.Summary != "echo: write the tests" {
		t.Fatalf("task = %+v, want the codex child's reply", task)
	}
}

const initialTools = "browser_act browser_console browser_open browser_record browser_resize browser_screenshot browser_snapshot browser_stop " +
	"delegate_task html_render orchestrator_capabilities request_secret task_status tool_search use_secret"

func TestACodexParentSeesTheZoesToolsAndDelegates(t *testing.T) {
	h, phone, _, parent := chatCodex(t, map[string]any{"access": "ask"})
	phone.Prompt(parent, "mcp tools/list")
	phone.WaitStream(parent, "assistant", "echo: "+initialTools+" zoes_thread_wait")

	phone.Prompt(parent, "mcp orchestrator_capabilities")
	capabilities := saysAbout(parent, "echo: ", "agents")
	phone.WaitFor("the capabilities, unasked", func(m Message) bool {
		if asked(m) {
			t.Fatalf("asked before a zoes tool: %s", m.Raw)
		}
		return capabilities(m)
	})

	phone.Prompt(parent, `mcp delegate_task {"task":"write the tests","title":"Tests"}`)
	task := settledAndWoken(h, phone, parent, "completed")
	if task.Agent != "codex" || task.Summary != "echo: write the tests" {
		t.Fatalf("task = %+v, want the codex child's reply", task)
	}
}

func TestAnACPParentSeesTheZoesToolsAndDelegates(t *testing.T) {
	h, phone, _, parent := chatACP(t, "grok", nil)
	phone.Prompt(parent, "mcp tools/list")
	phone.WaitStream(parent, "assistant", "echo: "+initialTools)

	phone.Prompt(parent, `mcp delegate_task {"task":"write the tests","title":"Tests"}`)
	task := settledAndWoken(h, phone, parent, "completed")
	if task.Agent != "grok" || task.Summary != "echo: write the tests" {
		t.Fatalf("task = %+v, want the grok child's reply", task)
	}
}
