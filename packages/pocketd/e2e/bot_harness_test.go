//go:build unix

package e2e

import (
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// saidBy waits for agent's reply that holds text, and gives it.
func saidBy(p *Phone, agent, text string) string {
	m := p.WaitFor("a reply holding "+text, func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == agent && m.Item.Kind == "assistant" && strings.Contains(m.Item.Text, text)
	})
	return m.Item.Text
}

// waitClosed waits for chat to be closed: by the update that closes it, or by the agent list, which says so if that
// update went by while the test waited for something else.
func waitClosed(p *Phone, chat string) {
	p.t.Helper()
	p.Send(map[string]any{"type": "agent.list", "id": "closed-" + chat})
	p.WaitFor("the chat to close", func(m Message) bool {
		if m.Type != "agent.list" {
			return statusOf(chat, "closed")(m)
		}
		var list struct{ Agents []proto.AgentSummary }
		json.Unmarshal([]byte(m.Raw), &list)
		return slices.ContainsFunc(list.Agents, func(a proto.AgentSummary) bool { return a.ID == chat && a.Status == "closed" })
	})
}

// A bot moved to Codex ends its Claude Home chat and opens the next on Codex, which says so and runs with the bot's
// preamble and none of the owner's own MCP servers. It answers, hands work to a bot on Claude, and starts a worker on
// a harness its owner allows; one on a harness not allowed is refused, naming the ones that are. After a restart it
// comes back as the same bot, with its preamble and servers again.
func TestABotOnCodexAnswersHandsOffAndStartsOnlyAllowedWorkers(t *testing.T) {
	h := Start(t, launchReady(""), func(h *Harness) { h.resume = true })
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, first := startBot(phone, h, "Reviewer")
	lead := createBot(phone, h, "Lead")
	phone.Send(map[string]any{"type": "bot.update", "id": "bu", "botId": bot, "patch": map[string]any{"agent": "codex", "workers": []string{"codex", "claude"}}})
	waitBot(phone, "the bot on codex", bot, func(b proto.BotInfo) bool { return b.Agent == "codex" })
	home := botChatOpens(phone, bot, first)
	waitClosed(phone, first)
	h.WaitScreen(botNow(h, bot).TerminalID, "echo: "+proto.BotKickoff)
	h.eventually("the switch notice", func() bool {
		chats := botTimeline(phone, "tl", map[string]any{"botId": bot}).Chats
		return len(chats) > 0 && slices.ContainsFunc(chats[len(chats)-1].Items, func(it proto.Item) bool {
			return it.Kind == "notice" && it.Text == "Switched from Claude Code to Codex" && it.Switch != nil && *it.Switch == proto.HarnessSwitch{From: "claude", To: "codex"}
		})
	})

	carriesTheBot := func() {
		t.Helper()
		fake := filepath.Join(h.Home, ".codex-fake")
		if s, _ := os.ReadFile(filepath.Join(fake, "instructions.txt")); !strings.Contains(string(s), "Reviewer") {
			t.Fatalf("developer instructions %q", s)
		}
		raw, _ := os.ReadFile(filepath.Join(fake, "mcp.json"))
		var config map[string]any
		_ = json.Unmarshal(raw, &config)
		if config["mcp_servers.owners-own.enabled"] != false || config["mcp_servers.zoes"] == nil {
			t.Fatalf("thread config %s", raw)
		}
	}
	carriesTheBot()

	phone.Prompt(home, "hello")
	saidBy(phone, home, "echo: hello")

	phone.Prompt(home, `mcp delegate_task {"task":"review the plan","bot":"Lead"}`)
	botChatOpens(phone, lead)

	phone.Prompt(home, `mcp delegate_task {"task":"build it","title":"Build","target":{"agent":"pi"},"project":"`+h.Repo+`"}`)
	if got := saidBy(phone, home, "Your workers run on"); !strings.Contains(got, "codex or claude") {
		t.Fatalf("a worker on pi: %s", got)
	}
	phone.Prompt(home, `mcp delegate_task {"task":"build it","title":"Build","target":{"agent":"claude"},"project":"`+h.Repo+`"}`)
	phone.WaitFor("the worker", func(m Message) bool { return m.Type == "agent.update" && m.Agent.Parent == home })
	if tasks := delegationsOf(phone, home); !slices.ContainsFunc(tasks, func(d proto.Delegation) bool { return d.Title == "Build" && d.Agent == "claude" }) {
		t.Fatalf("tasks = %+v", tasks)
	}

	for _, f := range []string{"mcp.json", "instructions.txt"} {
		os.Remove(filepath.Join(h.Home, ".codex-fake", f))
	}
	h.Restart()
	again := h.Owner(proto.CapBotsV2)
	again.WaitFor("the Codex chat back as the bot", func(m Message) bool {
		var l struct {
			Agents []proto.AgentSummary `json:"agents"`
			Agent  proto.AgentSummary   `json:"agent"`
		}
		_ = json.Unmarshal([]byte(m.Raw), &l)
		return slices.ContainsFunc(append(l.Agents, l.Agent), func(a proto.AgentSummary) bool {
			return a.ID == home && a.Restore == "resumed" && a.Bot != nil && a.Bot.ID == bot
		})
	})
	h.eventually("the resumed thread's config", func() bool {
		_, err := os.Stat(filepath.Join(h.Home, ".codex-fake", "instructions.txt"))
		return err == nil
	})
	carriesTheBot()
}

// A wake saved while its bot ran on Claude runs on Codex once the bot has moved there.
func TestAWakeSavedForClaudeRunsOnItsBotsNewHarness(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapAutomations)
	bot := createBot(phone, h, "Nightly")
	phone.Send(map[string]any{"type": "automation.save", "id": "as", "automation": map[string]any{
		"name": "Nightly", "prompt": "nightly check", "provider": "claude", "model": "opus", "folder": h.Repo, "botId": bot,
		"schedule": map[string]any{"kind": "days", "days": []int{1}, "time": "09:00"}, "enabled": true}})
	var auto string
	phone.WaitFor("the automation", func(m Message) bool {
		var a proto.Automations
		if m.Type == "automations" && json.Unmarshal([]byte(m.Raw), &a) == nil && len(a.Automations) == 1 {
			auto = a.Automations[0].ID
		}
		return auto != ""
	})
	phone.Send(map[string]any{"type": "bot.update", "id": "bu", "botId": bot, "patch": map[string]any{"agent": "codex"}})
	waitBot(phone, "the bot on codex", bot, func(b proto.BotInfo) bool { return b.Agent == "codex" })
	phone.Send(map[string]any{"type": "automation.run", "id": "ar", "automationId": auto})
	phone.WaitFor("the wake's chat on codex", func(m Message) bool {
		var u struct {
			Agent proto.AgentSummary `json:"agent"`
		}
		_ = json.Unmarshal([]byte(m.Raw), &u)
		return m.Type == "agent.update" && u.Agent.Bot != nil && u.Agent.Bot.ID == bot && u.Agent.Provider == "codex"
	})
}
