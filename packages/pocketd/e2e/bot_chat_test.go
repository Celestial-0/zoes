//go:build unix

package e2e

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func botList(m Message) []proto.BotInfo {
	var l proto.BotList
	if m.Type == "bot.list" {
		_ = json.Unmarshal([]byte(m.Raw), &l)
	}
	return l.Bots
}

func waitBot(p *Phone, what, id string, ok func(proto.BotInfo) bool) proto.BotInfo {
	var found proto.BotInfo
	p.WaitFor(what, func(m Message) bool {
		for _, b := range botList(m) {
			if b.ID == id && ok(b) {
				found = b
				return true
			}
		}
		return false
	})
	return found
}

// botNow is bot as a client connecting now is told of it.
func botNow(h *Harness, id string) proto.BotInfo {
	return waitBot(h.Owner(proto.CapBotsV2), "the bot list on hello", id, func(proto.BotInfo) bool { return true })
}

// botSoon waits for bot to be as a client connecting now is told of it. A client already connected may still hold
// lists that predate what it waits for.
func botSoon(h *Harness, what, id string, ok func(proto.BotInfo) bool) proto.BotInfo {
	var b proto.BotInfo
	h.eventually(what, func() bool { b = botNow(h, id); return ok(b) })
	return b
}

// createBot is a bot whose workers start at once.
func createBot(p *Phone, h *Harness, name string) string {
	p.Send(map[string]any{"type": "bot.create", "id": "bc-" + name, "name": name, "project": h.Repo, "job": "Help."})
	var id string
	p.WaitFor("the bot "+name, func(m Message) bool {
		for _, b := range botList(m) {
			if b.Name == name {
				id = b.ID
			}
		}
		return id != ""
	})
	p.Send(map[string]any{"type": "bot.update", "id": "bn-" + name, "botId": id, "patch": map[string]any{"newWork": "now"}})
	waitBot(p, "new work to start at once", id, func(b proto.BotInfo) bool { return b.NewWork == "now" })
	return id
}

func turnEnd(agent string) func(Message) bool {
	return func(m Message) bool { return m.Type == "agent.stream" && m.AgentID == agent && m.Item.Kind == "result" }
}

// homeChat waits for a Home chat of bot that is not one of notThese, and gives it with its terminal.
func homeChat(p *Phone, bot string, notThese ...string) (home, terminal string) {
	p.WaitFor("the bot's Home chat", func(m Message) bool {
		if m.Type == "agent.update" && strings.Contains(m.Raw, `"botId":"`+bot+`"`) && m.Agent.Status != "closed" && !slices.Contains(notThese, m.Agent.ID) {
			home, terminal = m.Agent.ID, m.Agent.TerminalID
		}
		return home != ""
	})
	return home, terminal
}

func namesTerminal(bot, terminal string) func(Message) bool {
	return func(m Message) bool {
		return slices.ContainsFunc(botList(m), func(b proto.BotInfo) bool { return b.ID == bot && b.TerminalID == terminal })
	}
}

// botChatOpens waits for a Home chat of bot that is not one of notThese to be the one the bot list names, which is
// once its history is the bot's.
func botChatOpens(p *Phone, bot string, notThese ...string) string {
	home, terminal := homeChat(p, bot, notThese...)
	p.WaitFor("the bot list to name the new chat", namesTerminal(bot, terminal))
	return home
}

// startBot makes a bot and opens its Home chat, past the first-run kickoff turn. The kickoff turn can end before the
// bot list names the chat, so it waits for both in either order.
func startBot(p *Phone, h *Harness, name string) (bot, home string) {
	bot = createBot(p, h, name)
	p.Send(map[string]any{"type": "bot.open", "id": "bo-" + name, "botId": bot})
	home, terminal := homeChat(p, bot)
	p.WaitAll("the bot list to name the chat and the kickoff turn's end", namesTerminal(bot, terminal), turnEnd(home))
	return bot, home
}

func botTimeline(p *Phone, id string, fields map[string]any) proto.BotTimeline {
	m := map[string]any{"type": "bot.timeline", "id": id}
	for k, v := range fields {
		m[k] = v
	}
	p.Send(m)
	var out proto.BotTimeline
	p.WaitFor("bot.timeline "+id, func(m Message) bool {
		if m.Type != "bot.timeline" || !strings.Contains(m.Raw, `"id":"`+id+`"`) {
			return false
		}
		_ = json.Unmarshal([]byte(m.Raw), &out)
		return true
	})
	return out
}

func saidIn(items []proto.Item, text string) bool {
	for _, it := range items {
		if it.Kind == "user" && strings.Contains(it.Text, text) {
			return true
		}
	}
	return false
}

// A bot's chat reads as one across its Home chats: after new_chat and a restart, bot.timeline still holds what the
// first chat said, oldest first, one entry per chat, and pages back across them.
func TestABotsHistoryReadsAcrossItsHomeChats(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, first := startBot(phone, h, "Scout")
	phone.Prompt(first, "remember the first chat")
	phone.WaitFor("the first reply", turnEnd(first))
	phone.Prompt(first, `mcp new_chat {}`)
	second := botChatOpens(phone, bot, first)
	phone.Prompt(second, "this is the second chat")
	phone.WaitFor("the second chat's reply", turnEnd(second))

	check := func(p *Phone, id string) {
		got := botTimeline(p, id, map[string]any{"botId": bot})
		if len(got.Chats) != 2 || got.Chats[0].AgentID != first || got.Chats[1].AgentID != second || got.HasOlder {
			t.Fatalf("chats = %+v", got)
		}
		if !saidIn(got.Chats[0].Items, "remember the first chat") || !saidIn(got.Chats[1].Items, "this is the second chat") {
			t.Fatalf("items = %+v", got.Chats)
		}
	}
	check(phone, "t1")

	newest := botTimeline(phone, "t2", map[string]any{"botId": bot, "limit": 1})
	if len(newest.Chats) != 1 || newest.Chats[0].AgentID != second || len(newest.Chats[0].Items) != 1 || !newest.HasOlder {
		t.Fatalf("newest page = %+v", newest)
	}
	older := botTimeline(phone, "t3", map[string]any{"botId": bot, "agentId": second, "beforeSeq": newest.Chats[0].Items[0].Seq})
	if len(older.Chats) == 0 || older.Chats[0].AgentID != first {
		t.Fatalf("older page = %+v", older)
	}

	h.Restart()
	check(h.Owner(proto.CapBotsV2), "t4")
}

// A reply the owner hasn't read marks the bot unread, with the item the divider goes above; reading it on one client
// clears it on every other, and an older read changes nothing.
func TestAReplyMarksTheBotUnreadUntilItIsRead(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	var unread proto.BotInfo
	h.eventually("the greeting unread", func() bool { unread = botNow(h, bot); return unread.Unread })
	if unread.UnreadAgentID != home || unread.UnreadItemID == "" {
		t.Fatalf("unread = %+v", unread)
	}
	other := h.Owner(proto.CapBotsV2)
	items := botTimeline(other, "t1", map[string]any{"botId": bot}).Chats[0].Items
	last := items[len(items)-1].Seq
	other.Send(map[string]any{"type": "bot.read", "id": "r1", "botId": bot, "agentId": home, "seq": last})
	botSoon(h, "the read to clear the first client", bot, func(b proto.BotInfo) bool { return !b.Unread })

	phone.Prompt(home, "say more")
	next := botSoon(h, "the next reply unread", bot, func(b proto.BotInfo) bool { return b.Unread })
	for _, it := range botTimeline(other, "t2", map[string]any{"botId": bot}).Chats[0].Items {
		if it.ID == next.UnreadItemID && (it.Seq <= last || it.Kind == "user") {
			t.Fatalf("the divider is above %+v", it)
		}
	}
	other.Send(map[string]any{"type": "bot.read", "id": "r2", "botId": bot, "agentId": home, "seq": 1})
	other.WaitFor("the older read's ack", func(m Message) bool { return m.Type == "ack" && m.ID == "r2" })
	if b := botNow(h, bot); !b.Unread {
		t.Fatalf("an older read cleared it: %+v", b)
	}
}

func pause(p *Phone, bot string, on bool) {
	p.Send(map[string]any{"type": "bot.update", "id": "pause", "botId": bot, "patch": map[string]any{"paused": on}})
	waitBot(p, "the bot paused or awake", bot, func(b proto.BotInfo) bool { return b.Paused == on })
}

func runsAre(ok func([]proto.Run) bool) func(Message) bool {
	return func(m Message) bool {
		var a proto.Automations
		if m.Type != "automations" || json.Unmarshal([]byte(m.Raw), &a) != nil {
			return false
		}
		return ok(a.Runs)
	}
}

// A paused bot takes no turn: the owner's prompts wait held, Run now is held once, and Wake sends all of it in order.
func TestAPausedBotHoldsWorkUntilItWakes(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapAutomations)
	bot, home := startBot(phone, h, "Scout")
	pause(phone, bot, true)

	phone.Prompt(home, "held one")
	phone.Prompt(home, "held two")
	held := waitQueue(phone, home, "both prompts held", allIn("held"))
	if queueTexts(held)[0] != "held one" {
		t.Fatalf("held = %v", queueTexts(held))
	}
	phone.Send(map[string]any{"type": "automation.save", "id": "as", "automation": map[string]any{
		"name": "Nightly", "prompt": "nightly check", "provider": "claude", "folder": h.Repo, "botId": bot, "resultsTo": "home",
		"schedule": map[string]any{"kind": "days", "days": []int{1}, "time": "09:00"}, "enabled": true}})
	var auto string
	phone.WaitFor("the automation", func(m Message) bool {
		var a proto.Automations
		if m.Type == "automations" && json.Unmarshal([]byte(m.Raw), &a) == nil && len(a.Automations) == 1 {
			auto = a.Automations[0].ID
		}
		return auto != ""
	})
	oneHeld := func(runs []proto.Run) bool { return len(runs) == 1 && runs[0].Status == "held" }
	phone.Send(map[string]any{"type": "automation.run", "id": "ar", "automationId": auto})
	phone.WaitFor("the held run", runsAre(oneHeld))
	phone.Send(map[string]any{"type": "automation.run", "id": "ar2", "automationId": auto})
	phone.WaitFor("the second Run now's ack", func(m Message) bool { return m.Type == "ack" && m.ID == "ar2" })
	if got := botTimeline(phone, "t1", map[string]any{"botId": bot}); saidIn(got.Chats[0].Items, "held one") {
		t.Fatal("a paused bot took a turn")
	}

	pause(phone, bot, false)
	// Read from the timeline: the stream can carry the first of them before the bot list says the bot is awake.
	var said []string
	n := 0
	h.eventually("the held work", func() bool {
		n++
		said = nil
		for _, it := range botTimeline(phone, fmt.Sprintf("held-%d", n), map[string]any{"botId": bot}).Chats[0].Items {
			for _, want := range []string{"held one", "held two", "nightly check"} {
				if it.Kind == "user" && strings.Contains(it.Text, want) {
					said = append(said, want)
				}
			}
		}
		return len(said) == 3
	})
	if !slices.Equal(said, []string{"held one", "held two", "nightly check"}) {
		t.Fatalf("order = %v", said)
	}
}

// Stop on a bot's chat also cancels the worker the interrupted turn started, and keeps the one an earlier turn did.
func TestStoppingABotCancelsTheWorkersItsTurnStarted(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	_, home := startBot(phone, h, "Scout")
	statuses := func() map[string]string {
		out := map[string]string{}
		for _, d := range delegationsOf(phone, home) {
			out[d.Title] = d.Status
		}
		return out
	}
	phone.Prompt(home, `mcp delegate_task {"task":"await never","title":"Earlier","project":"`+h.Repo+`"}`)
	phone.WaitFor("the earlier turn's end", turnEnd(home))
	h.eventually("the earlier worker", func() bool { return statuses()["Earlier"] == "working" })
	phone.Prompt(home, `mcp delegate_task {"task":"await never","title":"Now","mode":"wait","project":"`+h.Repo+`"}`)
	h.eventually("this turn's worker", func() bool { return statuses()["Now"] == "working" })

	phone.Send(map[string]any{"type": "agent.interrupt", "id": "stop-bot", "agentId": home})

	h.eventually("this turn's worker cancelled", func() bool { return statuses()["Now"] == "cancelled" })
	if got := statuses()["Earlier"]; got != "working" {
		t.Fatalf("the earlier worker is %s", got)
	}
}

// fakeGh answers for every branch with pull request 7 of acme/site, two commits behind main, and writes what it merges
// to merged.
func fakeGh(h *Harness) {
	bin := filepath.Join(h.Home, "bin")
	os.MkdirAll(bin, 0o755)
	os.WriteFile(filepath.Join(bin, "gh"), []byte(`#!/bin/sh
case "$*" in
"pr view"*) echo '{"number":7,"title":"Fix","url":"https://github.com/acme/site/pull/7","state":"OPEN","baseRefName":"main","headRefOid":"abc","mergeable":"MERGEABLE","additions":3,"deletions":1}' ;;
*/compare/*) echo 2 ;;
*/pulls/7/files*) printf '%s\n' '[{"filename":"api/a_test.go","patch":"@@ -1 +1,2 @@ func TestA(t *testing.T) {\n+\tt.Skip()"},{"filename":"web/b.ts"}]' ;;
*/pulls/7*) echo abc main ;;
"pr merge"*) echo "$*" >> "`+h.Home+`/merged" ;;
*) echo '{}' ;;
esac
`), 0o755)
	for _, rc := range []string{".zshenv", ".bash_profile", ".profile"} {
		f, err := os.OpenFile(filepath.Join(h.Home, rc), os.O_APPEND|os.O_WRONLY, 0o644)
		if err == nil {
			fmt.Fprintf(f, "export PATH='%s':$PATH\n", bin)
			f.Close()
		}
	}
	f, err := os.OpenFile(filepath.Join(h.Home, ".config", "fish", "config.fish"), os.O_APPEND|os.O_WRONLY, 0o644)
	if err == nil {
		fmt.Fprintf(f, "set -gx PATH '%s' $PATH\n", bin)
		f.Close()
	}
}

// A worker's result carries the pull request it opened, on its task and on the card the bot's chat gets.
func TestAWorkersResultCarriesItsPullRequest(t *testing.T) {
	h := Start(t, launchReady(""), fakeGh)
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp delegate_task {"task":"open it","title":"Fix","project":"`+h.Repo+`"}`)
	card := phone.WaitFor("the delivery card", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "delivery"
	})
	want := proto.PRRef{Repo: "acme/site", Number: 7}
	var got struct{ Item proto.Item }
	_ = json.Unmarshal([]byte(card.Raw), &got)
	if d := got.Item.Delivery; d == nil || len(d.PRs) != 1 || d.PRs[0].PRRef != want || d.PRs[0].TaskID != d.TaskIDs[0] {
		t.Fatalf("card = %s", card.Raw)
	}
	if tasks := delegationsOf(phone, home); len(tasks) != 1 || tasks[0].PR != want {
		t.Fatalf("tasks = %+v", tasks)
	}
	phone.Send(map[string]any{"type": "bot.activity", "id": "act", "botId": bot})
	reply := phone.WaitFor("the activity", func(m Message) bool { return m.Type == "bot.activity" && strings.Contains(m.Raw, `"id":"act"`) })
	var activity proto.BotActivity
	_ = json.Unmarshal([]byte(reply.Raw), &activity)
	if !slices.ContainsFunc(activity.Entries, func(e proto.ActivityEntry) bool {
		return e.Kind == proto.ActivityWorker && e.Bucket == proto.BucketDone && e.State == "completed" && e.PR == want
	}) {
		t.Fatalf("activity = %s", reply.Raw)
	}
}

// A bot that needs a connector asks with a card in its chat, which marks it unread; one it already has is not asked for.
func TestABotAsksForAConnectorWithACard(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp request_connector {"name":"jira","reason":"Read the sprint's tickets."}`)
	card := phone.WaitFor("the connector card", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "connector_request"
	})
	var got struct{ Item proto.Item }
	_ = json.Unmarshal([]byte(card.Raw), &got)
	want := proto.ConnectorRequest{Name: "jira", Reason: "Read the sprint's tickets."}
	if r := got.Item.ConnectorRequest; r == nil || *r != want {
		t.Fatalf("card = %s", card.Raw)
	}
	asked := func(p *Phone, id string) {
		items := botTimeline(p, id, map[string]any{"botId": bot}).Chats[0].Items
		if !slices.ContainsFunc(items, func(it proto.Item) bool { return it.Kind == "connector_request" && *it.ConnectorRequest == want }) {
			t.Fatalf("items = %+v", items)
		}
	}
	asked(phone, "t1")
	h.Restart()
	asked(h.Owner(proto.CapBotsV2), "t2")
}

// A bot hands its owner a file as a card, and bot.attachment reads back what it sent, even after the file changes.
// Nothing of pocketd's own state leaves that way, by a link either.
func TestABotSendsItsOwnerAFile(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot, home := startBot(phone, h, "Scout")
	report := filepath.Join(h.Repo, "report.txt")
	os.WriteFile(report, []byte("all green"), 0o644)
	phone.Prompt(home, `mcp send_file {"path":"`+report+`"}`)
	card := phone.WaitFor("the file card", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "file"
	})
	var got struct{ Item proto.Item }
	_ = json.Unmarshal([]byte(card.Raw), &got)
	f := got.Item.File
	if f == nil || f.Name != "report.txt" || f.Size != 9 || f.BotID != bot {
		t.Fatalf("card = %s", card.Raw)
	}
	os.WriteFile(report, []byte("changed"), 0o644)
	phone.Send(map[string]any{"type": "bot.attachment", "id": "ba", "botId": bot, "fileId": f.FileID})
	reply := phone.WaitFor("the file", func(m Message) bool { return m.Type == "bot.attachment" })
	var file proto.BotAttachment
	_ = json.Unmarshal([]byte(reply.Raw), &file)
	if file.Name != "report.txt" || string(file.Data) != "all green" {
		t.Fatalf("file = %s", reply.Raw)
	}
	phone.Send(map[string]any{"type": "bot.attachment", "id": "ba2", "botId": bot, "fileId": ".."})
	phone.WaitFor("the refusal", func(m Message) bool { return m.Type == "error" && m.ID == "ba2" })

	link := filepath.Join(h.Repo, "innocent.txt")
	if err := os.Symlink(filepath.Join(h.Home, "state", "pocketd.db"), link); err != nil {
		t.Fatal(err)
	}
	phone.Prompt(home, `mcp send_file {"path":"`+link+`"}`)
	h.eventually("the state file refused", func() bool {
		return slices.ContainsFunc(timelineOf(phone, home), func(s string) bool { return strings.Contains(s, "Bots send nothing of Zoes's own state") })
	})

	h.Restart()
	again := h.Owner(proto.CapBotsV2)
	items := botTimeline(again, "t1", map[string]any{"botId": bot}).Chats[0].Items
	if !slices.ContainsFunc(items, func(it proto.Item) bool { return it.Kind == "file" && *it.File == *f }) {
		t.Fatalf("items = %+v", items)
	}
}
