//go:build unix

package e2e

import (
	"testing"

	"pocketd/internal/proto"
)

func TestABrowserToolReachesTheDesktopAndReturnsToTheCallingChat(t *testing.T) {
	h, phone, _, agent := chatClaude(t)
	desktop := h.DialOwner()
	desktop.Send(map[string]any{"type": "hello", "id": "h", "clientId": proto.ClientDesktop, "protocolVersion": 3, "caps": []string{proto.CapRegistryV2, proto.CapBrowser}})
	desktop.Send(map[string]any{"type": "agent.list", "id": "browser-ready"})
	desktop.WaitFor("desktop connected", func(m Message) bool { return m.Type == "agent.list" && m.ID == "browser-ready" })
	phone.Prompt(agent, `mcp browser_open {"url":"http://localhost:5173/"}`)
	request := desktop.WaitFor("browser request", func(m Message) bool { return m.Type == "browser.request" })
	if request.AgentID != agent || request.ID == "" {
		t.Fatalf("wrong caller: %s", request.Raw)
	}
	desktop.Send(map[string]any{"type": "browser.result", "id": request.ID, "result": map[string]any{"value": map[string]string{"title": "Zoes test browser"}}})
	phone.WaitFor("browser reply", saysAbout(agent, "Zoes test browser"))
}
