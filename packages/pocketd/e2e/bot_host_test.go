//go:build unix

package e2e

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"

	"pocketd/internal/proto"
)

// botSaid waits for bot's history, as the owner's computer keeps it, to hold an assistant item with text in one of
// chats (any, when none is named).
func botSaid(h *Harness, p *Phone, bot, text string, chats ...string) {
	h.t.Helper()
	n := 0
	h.eventually("the bot to say "+text, func() bool {
		n++
		for _, c := range botTimeline(p, fmt.Sprintf("said-%d", n), map[string]any{"botId": bot}).Chats {
			if len(chats) > 0 && !slices.Contains(chats, c.AgentID) {
				continue
			}
			for _, it := range c.Items {
				if it.Kind == "assistant" && strings.Contains(it.Text, text) {
					return true
				}
			}
		}
		return false
	})
}

// moveBot sets bot to run on host ("" for this computer) and waits for the list to say so.
func moveBot(p *Phone, bot, host string, ok func(proto.BotInfo) bool) proto.BotInfo {
	p.Send(map[string]any{"type": "bot.update", "id": "move-" + host, "botId": bot, "patch": map[string]any{"host": host}})
	return waitBot(p, "the bot on "+host, bot, func(b proto.BotInfo) bool { return b.Host == host && ok(b) })
}

// A bot set to run on a linked host answers from there: its Home chat runs in its folder on the host, its worker's
// worktree is on the host, and what the run changes in its folder and memory comes back to the owner's computer, which
// keeps the bot.
func TestABotOnALinkedHostAnswersFromItAndItsMemoryComesBack(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")

	b := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return strings.HasPrefix(b.HomeAgentID, "devbox/") })
	home := b.HomeAgentID
	if b.TerminalID != "" || b.HostError != "" {
		t.Fatalf("bot = %+v", b)
	}
	hostState, _ := filepath.EvalSymlinks(host.Home)
	there, ok := hostAgent(t, host, home)
	cwd, _ := filepath.EvalSymlinks(there.Cwd)
	if !ok || !strings.HasPrefix(cwd, hostState) || there.Bot == nil || there.Bot.ID != bot {
		t.Fatalf("the Home chat on the host = %+v (listed %v); want it as %s in its folder under %s", there, ok, bot, host.Home)
	}
	if _, err := os.Stat(filepath.Join(mac.Home, "state", "bots", bot, "SOUL.md")); err != nil {
		t.Fatalf("the bot's folder here: %v", err)
	}

	phone.Prompt(home, "hello from the owner")
	botSaid(mac, phone, bot, "hello from the owner")

	// The run writes a note in its folder there and saves a fact; both come back once its turn ends.
	if err := os.WriteFile(filepath.Join(host.Home, "state", "bots", bot, "memory", "learned.md"), []byte("deploys on Fridays"), 0o600); err != nil {
		t.Fatal(err)
	}
	phone.Prompt(home, `mcp remember {"text":"Tests need Docker"}`)
	botSaid(mac, phone, bot, "remembered")
	mac.eventually("the note back here", func() bool {
		body, _ := os.ReadFile(filepath.Join(mac.Home, "state", "bots", bot, "memory", "learned.md"))
		return string(body) == "deploys on Fridays"
	})
	mac.eventually("the fact back here", func() bool {
		body, _ := os.ReadFile(filepath.Join(mac.Home, "state", "bots", bot, "MEMORY.md"))
		return strings.Contains(string(body), "Tests need Docker")
	})

	// It names the repo by its path on the host it runs on, and a host as well: its worker starts beside it all the same.
	phone.Prompt(home, `mcp delegate_task {"task":"build it","title":"Build","target":{"environmentId":"devbox"},"project":"`+host.Repo+`"}`)
	botSaid(mac, phone, bot, "taskId")
	hostHome, _ := filepath.EvalSymlinks(host.UserHome())
	host.eventually("the worker on the host", func() bool {
		var list proto.AgentList
		raw := host.Owner().WaitFor("the host's agents", func(m Message) bool { return m.Type == "agent.list" }).Raw
		if err := json.Unmarshal([]byte(raw), &list); err != nil {
			return false
		}
		for _, a := range list.Agents {
			if a.Bot != nil && a.Bot.ID == bot && a.ID != strings.TrimPrefix(home, "devbox/") && strings.HasPrefix(a.Cwd, hostHome) && a.Worktree != "" {
				return true
			}
		}
		return false
	})
}

// A hand-off to a bot on a linked host is answered: the turn it starts there settles the sender's task with its reply.
func TestAHandOffToABotOnALinkedHostIsAnswered(t *testing.T) {
	mac, _ := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	_, lead := startBot(phone, mac, "Lead")
	builder := createBot(phone, mac, "Builder")
	moveBot(phone, builder, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" })

	phone.Prompt(lead, `mcp delegate_task {"task":"greet the lead","title":"Greet","bot":"Builder"}`)
	mac.eventually("the hand-off's answer", func() bool {
		return slices.ContainsFunc(delegationsOf(phone, lead), func(d proto.Delegation) bool {
			return d.Title == "Greet" && d.Status == "completed" && strings.Contains(d.Summary, "greet the lead")
		})
	})
}

// A bot whose host goes away mid-turn says so, keeps its folder here, holds what is sent to it, and runs here once its owner
// moves it back.
func TestABotWhoseHostIsGoneFailsVisiblyAndRunsHereInstead(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")
	home := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" }).HomeAgentID
	if err := os.WriteFile(filepath.Join(host.Home, "state", "bots", bot, "SOUL.md"), []byte("I build things.\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	phone.Prompt(home, "hello")

	// Read the first-run update before querying history. botSaid consumes
	// unrelated messages on this socket, but the reply stays in the timeline.
	waitBot(phone, "the first run over here", bot, func(b proto.BotInfo) bool { return !b.FirstRun })
	botSaid(mac, phone, bot, "hello")

	// It goes mid-turn.
	phone.Prompt(home, "hang")
	host.eventually("the turn on the host", func() bool {
		a, ok := hostAgent(t, host, home)
		return ok && a.Status == "working"
	})
	host.Stop(syscall.SIGKILL)
	waitBot(phone, "the host's failure", bot, func(b proto.BotInfo) bool { return b.HostError == "Couldn't reach devbox" })
	if soul, _ := os.ReadFile(filepath.Join(mac.Home, "state", "bots", bot, "SOUL.md")); string(soul) != "I build things.\n" {
		t.Fatalf("the bot's soul here = %q", soul)
	}
	phone.Prompt(home, "while you were away")
	phone.Send(map[string]any{"type": "queue.list", "id": "held", "agentId": home})
	if held := phone.WaitFor("the held message", func(m Message) bool { return m.ID == "held" }).Raw; !strings.Contains(held, "while you were away") {
		t.Fatalf("queue = %s", held)
	}
	phone.Send(map[string]any{"type": "bot.open", "id": "retry", "botId": bot})
	phone.WaitFor("the retry's answer", func(m Message) bool { return m.ID == "retry" })

	phone.Send(map[string]any{"type": "bot.update", "id": "here", "botId": bot, "patch": map[string]any{"host": ""}})
	here := botChatOpens(phone, bot, home)
	if b := botNow(mac, bot); b.Host != "" || b.HostError != "" || b.HomeAgentID != "" {
		t.Fatalf("bot here = %+v", b)
	}
	botSaid(mac, phone, bot, "while you were away", here)
}

// What is sent to a bot while its host is away waits, and reaches the bot there once the host is back.
func TestABotsHeldWorkReachesItWhenItsHostIsBack(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")
	home := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" }).HomeAgentID
	phone.Prompt(home, "hello")
	botSaid(mac, phone, bot, "hello")

	host.Stop(syscall.SIGTERM)
	waitBot(phone, "the host's failure", bot, func(b proto.BotInfo) bool { return b.HostError != "" })
	phone.Prompt(home, "while you were away")

	host.up()
	waitBot(phone, "the host back", bot, func(b proto.BotInfo) bool { return b.HostError == "" })
	botSaid(mac, phone, bot, "while you were away", home)
}

// A bot on a linked host that its owner moves to another harness gets its next Home chat there, which says so, once
// the turn under way is over; the old chat closes.
func TestSwitchingTheHarnessOfABotOnALinkedHostOpensAChatThereThatSaysSo(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")
	first := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" }).HomeAgentID
	phone.Prompt(first, "hello")
	botSaid(mac, phone, bot, "hello")

	phone.Prompt(first, "hang")
	mac.eventually("the turn mirrored here", func() bool {
		a, ok := hostAgent(t, host, first)
		return ok && a.Status == "working"
	})
	phone.Send(map[string]any{"type": "bot.update", "id": "switch", "botId": bot, "patch": map[string]any{"agent": "codex"}})
	waitBot(phone, "the bot on codex", bot, func(b proto.BotInfo) bool { return b.Agent == "codex" })
	if a, ok := hostAgent(t, host, first); !ok || a.Status != "working" || botNow(mac, bot).HomeAgentID != first {
		t.Fatalf("the switch cut the turn short: %+v", a)
	}
	_, theirs, _ := strings.Cut(first, "/")
	host.Owner().Send(map[string]any{"type": "agent.interrupt", "id": "stop", "agentId": theirs})

	next := waitBot(phone, "the next Home chat", bot, func(b proto.BotInfo) bool { return b.HomeAgentID != "" && b.HomeAgentID != first }).HomeAgentID
	n := 0
	mac.eventually("the switch notice", func() bool {
		n++
		for _, c := range botTimeline(phone, fmt.Sprintf("switch-%d", n), map[string]any{"botId": bot}).Chats {
			if c.AgentID == next && slices.ContainsFunc(c.Items, func(it proto.Item) bool {
				return it.Kind == "notice" && it.Switch != nil && *it.Switch == proto.HarnessSwitch{From: "claude", To: "codex"}
			}) {
				return true
			}
		}
		return false
	})
	if a, ok := hostAgent(t, host, next); !ok || a.Provider != "codex" {
		t.Fatalf("the next chat = %+v (listed %v)", a, ok)
	}
	host.eventually("the old chat closed", func() bool {
		a, ok := hostAgent(t, host, first)
		return !ok || a.Status == "closed"
	})
}

// A prompt to a bot's Home chat on a linked host is told what came of it, so the sender stops holding it: started,
// or queued while the host is away. The same prompt sent again reaches the bot once.
func TestAPromptToABotOnALinkedHostIsToldItsDelivery(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator, proto.CapDelivery)
	bot := createBot(phone, mac, "Builder")
	home := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" }).HomeAgentID
	for _, when := range []string{"sent", "sent again"} {
		sendsOnce(phone, "p-1", home, "only once")
		phone.WaitAll("the ack and the start, "+when,
			func(m Message) bool { return m.Type == "ack" && m.ID == "p-1" },
			deliveryOf("p-1", "started"))
	}
	botSaid(mac, phone, bot, "echo: only once")
	asked := 0
	for _, c := range botTimeline(phone, "once", map[string]any{"botId": bot}).Chats {
		for _, it := range c.Items {
			if it.Kind == "user" && it.Text == "only once" {
				asked++
			}
		}
	}
	if asked != 1 {
		t.Fatalf("the bot got the prompt %d times", asked)
	}

	host.Stop(syscall.SIGTERM)
	waitBot(phone, "the host's failure", bot, func(b proto.BotInfo) bool { return b.HostError != "" })
	sendsOnce(phone, "p-2", home, "while you were away")
	phone.WaitAll("the ack and the hold",
		func(m Message) bool { return m.Type == "ack" && m.ID == "p-2" },
		deliveryOf("p-2", "queued"))
}
