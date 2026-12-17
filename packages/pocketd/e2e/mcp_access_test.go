//go:build unix

package e2e

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"testing"
	"time"

	"pocketd/internal/ops"
)

func TestAnMCPCallWithABadTokenIsRefusedWith401(t *testing.T) {
	h, _, term, _ := chatClaude(t)
	url, auth := zoesOf(t, h, term)
	if got := toolsListStatus(t, url, auth); got != http.StatusOK {
		t.Fatalf("its own token: status %d", got)
	}
	for name, bad := range map[string]string{"none": "", "wrong": "Bearer not-a-token", "not a bearer": "Basic dXNlcjpwYXNz"} {
		if got := toolsListStatus(t, url, bad); got != http.StatusUnauthorized {
			t.Errorf("%s: status %d, want 401", name, got)
		}
	}
}

func TestAnMCPTokenOfASessionThatClosedIsRefusedWith401(t *testing.T) {
	h, phone, term, agent := chatClaude(t)
	url, auth := zoesOf(t, h, term)
	if got := toolsListStatus(t, url, auth); got != http.StatusOK {
		t.Fatalf("before it closed: status %d", got)
	}
	h.Ops().Send(ops.Msg{Op: "close", ID: term})
	phone.WaitStatus(agent, "closed")
	h.eventually("its token revoked", func() bool { return toolsListStatus(t, url, auth) == http.StatusUnauthorized })
}

func TestAnMCPTokenOfASessionStillRunningWorksAfterADayIdle(t *testing.T) {
	h, _, term, _ := chatClaude(t)
	url, auth := zoesOf(t, h, term)
	if got := toolsListStatus(t, url, auth); got != http.StatusOK {
		t.Fatalf("fresh: status %d", got)
	}
	db, err := sql.Open("sqlite", "file:"+filepath.Join(h.Home, "state", "orchestrator.db")+"?_pragma=busy_timeout(5000)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	dayAgo := time.Now().Add(-25 * time.Hour).UnixMilli()
	for _, set := range []string{"last_alive = ?", "last_alive = ?, expired = 1"} {
		if _, err := db.Exec(`UPDATE tokens SET `+set+` WHERE session_id = ? AND revoked = 0`, dayAgo, term); err != nil {
			t.Fatal(err)
		}
		if got := toolsListStatus(t, url, auth); got != http.StatusOK {
			t.Errorf("after SET %s: status %d, want 200", set, got)
		}
	}
}

func TestAStartThatResumesNoAgentsRevokesTheTokensOfTheSessionsItClosesAndRemovesTheirConfig(t *testing.T) {
	h, _, term, _ := chatClaude(t)
	before, auth := zoesOf(t, h, term)

	h.Restart()

	u, _ := url.Parse(before)
	u.Host = fmt.Sprintf("127.0.0.1:%d", mcpPort(t, h))
	h.eventually("its token revoked", func() bool { return toolsListStatus(t, u.String(), auth) == http.StatusUnauthorized })
	if _, err := os.Stat(filepath.Join(h.Home, "state", "mcp", term+".json")); !os.IsNotExist(err) {
		t.Fatalf("its MCP config: %v", err)
	}
}

func TestAToolCallOverTheCallersAccessIsRefusedAsForbidden(t *testing.T) {
	h, phone, _, parent := chatClaude(t)
	create(phone, "r2", inRepo(h, map[string]any{"chat": true, "access": "full"}))
	broader := reply(phone, "agent.created", "error")
	if broader.Type != "agent.created" {
		t.Fatalf("got %s", broader.Raw)
	}
	args, _ := json.Marshal(map[string]string{"threadId": broader.AgentID, "message": "hello from below"})
	phone.Prompt(parent, "mcp zoes_thread_send "+string(args))
	phone.WaitFor("the refusal", saysAbout(parent, `"code":"forbidden"`, "broader than this session"))
	if got := timelineOf(phone, broader.AgentID); len(got) != 0 {
		t.Fatalf("the session above it got %q", got)
	}
}

func TestAnUpgradeKeepsTheMCPPortAndAChildLaunchedBeforeItStillCallsATool(t *testing.T) {
	h, phone, _, parent := chatClaude(t)
	phone.Prompt(parent, `mcp delegate_task {"task":"hello","title":"Hi"}`)
	task := settledAndWoken(h, phone, parent, "completed")
	before := mcpPort(t, h)

	h.Upgrade()

	if after := mcpPort(t, h); after != before {
		t.Fatalf("the MCP port was %d before the upgrade and %d after", before, after)
	}
	again := h.Owner()
	// The child is adopted again a moment after the upgrade; until then a prompt is refused.
	result := saysAbout(task.ChildID, `"limits"`)
	said := false
	h.eventually("the child takes a prompt", func() bool {
		again.Prompt(task.ChildID, "mcp orchestrator_capabilities")
		return again.WaitFor("the prompt's answer", func(m Message) bool {
			said = said || result(m)
			return m.ID == "prompt-mcp orchestrator_capabilities" && (m.Type == "ack" || m.Type == "error")
		}).Type == "ack"
	})
	if !said {
		again.WaitFor("the child's tool result", result)
	}
}

func TestAnUpgradeKeepsTheZoesToolsOfAChatCodexThatKeepsItsFirstTokenAndItsCloseRevokesThem(t *testing.T) {
	h, _, term, parent := chatCodex(t, nil)
	url, auth := codexZoesOf(t, h)

	h.Upgrade()

	again := h.Owner()
	capabilities := saysAbout(parent, "echo: ", "agents")
	said := false
	h.eventually("the capabilities after the upgrade", func() bool {
		again.Prompt(parent, "mcp orchestrator_capabilities")
		return again.WaitFor("the prompt's answer", func(m Message) bool {
			said = said || capabilities(m)
			return m.ID == "prompt-mcp orchestrator_capabilities" && (m.Type == "ack" || m.Type == "error")
		}).Type == "ack"
	})
	if !said {
		again.WaitFor("the capabilities", capabilities)
	}
	again.Prompt(parent, `mcp delegate_task {"task":"write the tests","title":"Tests"}`)
	settledAndWoken(h, again, parent, "completed")

	h.Ops().Send(ops.Msg{Op: "close", ID: term})
	again.WaitStatus(parent, "closed")
	h.eventually("its first token revoked", func() bool { return toolsListStatus(t, url, auth) == http.StatusUnauthorized })
	if n := liveTokens(t, h, term); n != 0 {
		t.Fatalf("%d of its tokens still live after close", n)
	}
}

func codexZoesOf(t *testing.T, h *Harness) (url, auth string) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join(h.Home, ".codex-fake", "mcp.json"))
	if err != nil {
		t.Fatal(err)
	}
	var cfg map[string]struct {
		URL     string            `json:"url"`
		Headers map[string]string `json:"http_headers"`
	}
	json.Unmarshal(raw, &cfg)
	s := cfg["mcp_servers.zoes"]
	return s.URL, s.Headers["Authorization"]
}

func liveTokens(t *testing.T, h *Harness, terminal string) int {
	t.Helper()
	db, err := sql.Open("sqlite", "file:"+filepath.Join(h.Home, "state", "orchestrator.db")+"?_pragma=busy_timeout(5000)")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	var n int
	if err := db.QueryRow(`SELECT COUNT(*) FROM tokens WHERE session_id = ? AND revoked = 0`, terminal).Scan(&n); err != nil {
		t.Fatal(err)
	}
	return n
}

func mcpPort(t *testing.T, h *Harness) int {
	t.Helper()
	port, _ := strconv.Atoi(configRow(t, h, "mcp.port"))
	if port == 0 {
		t.Fatal("no MCP port saved in pocketd.db")
	}
	return port
}
