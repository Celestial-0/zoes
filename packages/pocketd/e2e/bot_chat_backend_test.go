//go:build unix

package e2e

import (
	"encoding/base64"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// aPNG is one pixel.
const aPNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="

// marked waits for bot's marks on item to be reactions.
func marked(p *Phone, item string, reactions ...string) {
	p.WaitFor(fmt.Sprintf("the marks %v", reactions), func(m Message) bool {
		var b proto.BotMarks
		if m.Type != "bot.marks" || json.Unmarshal([]byte(m.Raw), &b) != nil {
			return false
		}
		for _, x := range b.Marks {
			if x.ItemID == item {
				return slices.Equal(x.Reactions, reactions)
			}
		}
		return len(reactions) == 0
	})
}

// botItems is bot's whole chat as the client p reads it now.
func botItems(p *Phone, id, bot string) (out []proto.Item) {
	for _, c := range botTimeline(p, id, map[string]any{"botId": bot}).Chats {
		out = append(out, c.Items...)
	}
	return out
}

func TestAReactionReachesTheOtherClientAndOutlivesARestart(t *testing.T) {
	h := Start(t, launchReady(""))
	phone, other := h.Owner(proto.CapBotsV2), h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	items := botItems(phone, "t1", bot)
	item := items[slices.IndexFunc(items, func(it proto.Item) bool { return it.Kind == "assistant" })].ID
	react := func(p *Phone, emoji string) {
		p.Send(map[string]any{"type": "bot.react", "id": "r-" + emoji, "botId": bot, "agentId": home, "itemId": item, "emoji": emoji})
	}
	react(phone, "👍")
	marked(other, item, "👍")

	h.Restart()
	again, second := h.Owner(proto.CapBotsV2), h.Owner(proto.CapBotsV2)
	react(again, "🎉")
	marked(second, item, "👍", "🎉")
	react(again, "👍")
	marked(second, item, "🎉")
}

func TestAReplyAndAFileShowOnTheOwnersMessageAndReachTheAgentAsText(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, first := startBot(phone, h, "Scout")
	phone.Prompt(first, "the old sitemap")
	phone.WaitFor("the first reply", turnEnd(first))
	items := botItems(phone, "t1", bot)
	old := items[slices.IndexFunc(items, func(it proto.Item) bool {
		return it.Kind == "assistant" && strings.Contains(it.Text, "the old sitemap")
	})]
	phone.Prompt(first, `mcp new_chat {}`)
	home := botChatOpens(phone, bot, first)

	putFile(phone, bot, "f1", "chart.png")
	phone.Send(map[string]any{"type": "agent.prompt", "id": "p1", "agentId": home, "text": "Why that one?", "replyTo": map[string]any{"agentId": first, "itemId": old.ID}, "files": []string{"f1"}})
	phone.WaitFor("the reply's end", turnEnd(home))

	check := func(p *Phone, id string) {
		t.Helper()
		items := botItems(p, id, bot)
		i := slices.IndexFunc(items, func(it proto.Item) bool { return it.Kind == "user" && it.Text == "Why that one?" })
		if i < 0 {
			t.Fatalf("items = %+v", items)
		}
		it := items[i]
		if it.ReplyTo == nil || *it.ReplyTo != (proto.ReplyTo{AgentID: first, ItemID: old.ID, Snippet: "echo: the old sitemap"}) {
			t.Fatalf("replyTo = %+v", it.ReplyTo)
		}
		if len(it.Files) != 1 || it.Files[0] != (proto.ItemFile{FileID: "f1", Name: "chart.png", Kind: "image", Width: 1, Height: 1}) {
			t.Fatalf("files = %+v", it.Files)
		}
	}
	check(phone, "t2")
	if !slices.ContainsFunc(botItems(phone, "t3", bot), func(it proto.Item) bool {
		return it.Kind == "assistant" && strings.Contains(it.Text, "> echo: the old sitemap") && strings.Contains(it.Text, "/bot-files/"+bot+"/f1/chart.png")
	}) {
		t.Fatalf("the agent wasn't sent the quote and the file: %+v", botItems(phone, "t4", bot))
	}
	h.Restart()
	check(h.Owner(proto.CapBotsV2), "t5")
}

func putFile(p *Phone, bot, id, name string) {
	p.Send(map[string]any{"type": "bot.attachment.put", "id": "put-" + id, "botId": bot, "fileId": id, "name": name, "index": 0, "data": aPNG, "last": true})
	p.WaitFor("the file kept", func(m Message) bool { return m.Type == "bot.attachment.done" && m.ID == "put-"+id })
}

// A file sent to a bot on a linked host is in the bot's folder there before its turn, and shows on the owner's other
// clients here.
func TestAFileSentToABotOnALinkedHostIsReadableThere(t *testing.T) {
	mac, host := linkedHost(t)
	phone := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")
	home := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return b.HomeAgentID != "" }).HomeAgentID

	putFile(phone, bot, "f1", "chart.png")
	phone.Send(map[string]any{"type": "agent.prompt", "id": "p1", "agentId": home, "text": "what is this", "files": []string{"f1"}})
	botSaid(mac, phone, bot, host.Home+"/state/bot-files/"+bot+"/f1/chart.png")

	other := mac.Owner(proto.CapBotsV2)
	items := botItems(other, "t1", bot)
	if !slices.ContainsFunc(items, func(it proto.Item) bool {
		return it.Kind == "user" && it.Text == "what is this" && len(it.Files) == 1 && it.Files[0].Width == 1
	}) {
		t.Fatalf("items = %+v", items)
	}
	other.Send(map[string]any{"type": "bot.attachment", "id": "ba", "botId": bot, "fileId": "f1"})
	var got proto.BotAttachment
	json.Unmarshal([]byte(other.WaitFor("the file", func(m Message) bool { return m.Type == "bot.attachment" }).Raw), &got)
	if base64.StdEncoding.EncodeToString(got.Data) != aPNG {
		t.Fatalf("file = %+v", got)
	}

	phone.Prompt(home, "await never")
	waitBot(phone, "its turn on the host counted", bot, func(b proto.BotInfo) bool { return b.Running == 1 })
	phone.Send(map[string]any{"type": "bot.stop", "id": "st", "botId": bot})
	stoppedIs(phone, "st", 1, 0, 0)
	mac.eventually("the stop on the mirrored chat", func() bool {
		return slices.ContainsFunc(botItems(phone, "t2", bot), func(it proto.Item) bool { return it.Stopped != nil && it.Stopped.By == "owner" })
	})
	mac.eventually("nothing running", func() bool { return botNow(mac, bot).Running == 0 })
}

func stoppedIs(p *Phone, id string, turns, workers, queued int) {
	p.t.Helper()
	var got proto.BotsStopped
	json.Unmarshal([]byte(p.WaitFor("what "+id+" stopped", func(m Message) bool { return (m.Type == "bots.stopped" || m.Type == "error") && m.ID == id }).Raw), &got)
	if got.Type != "bots.stopped" || got.Turns != turns || got.Workers != workers || got.Queued != queued {
		p.t.Fatalf("%s stopped %+v, want %d turns, %d workers, %d queued", id, got, turns, workers, queued)
	}
}

// Stop all ends a bot's turn and every worker it has going, also the ones earlier turns started, and says who stopped it.
func TestStopAllEndsABotsTurnAndItsWorkers(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp delegate_task {"task":"await never","title":"Earlier","project":"`+h.Repo+`"}`)
	phone.WaitFor("the earlier turn's end", turnEnd(home))
	phone.Prompt(home, "await never")
	waitBot(phone, "a turn and a worker", bot, func(b proto.BotInfo) bool { return b.Running == 2 })

	phone.Send(map[string]any{"type": "bots.stop", "id": "all"})
	stoppedIs(phone, "all", 1, 1, 0)
	h.eventually("nothing running", func() bool { return botNow(h, bot).Running == 0 })
	if ds := delegationsOf(phone, home); len(ds) != 1 || ds[0].Status != "cancelled" {
		t.Fatalf("delegations = %+v", ds)
	}
	h.eventually("the Stopped mark", func() bool {
		items := botItems(phone, "t1", bot)
		return slices.ContainsFunc(items, func(it proto.Item) bool { return it.Kind == "result" && it.Stopped != nil && it.Stopped.By == "owner" })
	})
	phone.Send(map[string]any{"type": "bots.stop", "id": "again"})
	stoppedIs(phone, "again", 0, 0, 0)
}

// A reply and a file sent while the bot is busy or paused stay with the message: steered into the turn, queued behind
// it, or held until it wakes.
func TestAReplyAndAFileStayWithAMessageThatWaits(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, "the old sitemap")
	phone.WaitFor("the first reply", turnEnd(home))
	items := botItems(phone, "t1", bot)
	old := items[slices.IndexFunc(items, func(it proto.Item) bool {
		return it.Kind == "assistant" && strings.Contains(it.Text, "the old sitemap")
	})]
	putFile(phone, bot, "f1", "chart.png")
	send := func(text string, queue bool) {
		phone.Send(map[string]any{"type": "agent.prompt", "id": text, "agentId": home, "text": text, "queue": queue, "replyTo": map[string]any{"agentId": home, "itemId": old.ID}, "files": []string{"f1"}})
		phone.WaitFor("the ack of "+text, func(m Message) bool { return m.Type == "ack" && m.ID == text })
	}
	n := 0
	arrives := func(text string) {
		t.Helper()
		h.eventually(text+" with its reply and file", func() bool {
			n++
			items := botItems(phone, fmt.Sprintf("w%d", n), bot)
			return slices.ContainsFunc(items, func(it proto.Item) bool {
				return it.Kind == "user" && it.Text == text && it.ReplyTo != nil && it.ReplyTo.ItemID == old.ID && len(it.Files) == 1
			}) && slices.ContainsFunc(items, func(it proto.Item) bool {
				return it.Kind == "assistant" && strings.Contains(it.Text, "> echo: the old sitemap\n\n"+text) && strings.Contains(it.Text, "/f1/chart.png")
			})
		})
	}
	phone.Prompt(home, "await go")
	h.eventually("the turn", func() bool { return botNow(h, bot).Running == 1 })
	send("steered", false)
	send("queued", true)
	if err := os.WriteFile(filepath.Join(h.UserHome(), "go"), nil, 0o600); err != nil {
		t.Fatal(err)
	}
	arrives("steered")
	arrives("queued")

	h.eventually("the turn's end", func() bool { return botNow(h, bot).Running == 0 })
	pause(phone, bot, true)
	send("held", false)
	pause(phone, bot, false)
	arrives("held")
}
