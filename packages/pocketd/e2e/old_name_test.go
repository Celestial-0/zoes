//go:build unix

package e2e

import (
	"bytes"
	"encoding/json"
	"net/http"
	"strings"
	"testing"
)

func TestAChatCallingAToolByItsNameFromBeforeTheRenameGetsItsResult(t *testing.T) {
	_, phone, _, agent := chatClaude(t)
	phone.Prompt(agent, "mcp anywhere_thread_list {}")
	phone.WaitFor("the old name's result", saysAbout(agent, `"threads"`, `"threadId"`))
}

func TestTheMCPServerCallsItselfZoesAndListsNoToolUnderTheOldName(t *testing.T) {
	h, _, term, _ := chatClaude(t)
	url, auth := zoesOf(t, h, term)
	if url == "" {
		t.Fatal("the session's MCP config has no zoes server")
	}
	var init struct {
		Result struct {
			ServerInfo struct{ Name string } `json:"serverInfo"`
		}
	}
	mcpPost(t, url, auth, `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"e2e","version":"0"}}}`, &init)
	if init.Result.ServerInfo.Name != "zoes" {
		t.Fatalf("serverInfo.name = %q", init.Result.ServerInfo.Name)
	}
	var list struct {
		Result struct {
			Tools []struct{ Name string }
		}
	}
	mcpPost(t, url, auth, `{"jsonrpc":"2.0","id":2,"method":"tools/list"}`, &list)
	if len(list.Result.Tools) == 0 {
		t.Fatal("no tools listed")
	}
	for _, tool := range list.Result.Tools {
		if strings.HasPrefix(tool.Name, "anywhere_") {
			t.Errorf("listed %s", tool.Name)
		}
	}
}

func mcpPost(t *testing.T, url, auth, body string, into any) {
	t.Helper()
	req, _ := http.NewRequest(http.MethodPost, url, bytes.NewBufferString(body))
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", auth)
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if err := json.NewDecoder(resp.Body).Decode(into); err != nil {
		t.Fatalf("status %d: %v", resp.StatusCode, err)
	}
}
