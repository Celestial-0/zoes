//go:build unix

package e2e

import (
	"strings"
	"testing"

	"pocketd/internal/proto"
)

// A new bot's Home chat opens on its own with the hidden kickoff turn, shown as the "Bot created" notice; its first run
// lasts until the owner's first message is answered.
func TestANewBotIsKickedOffAndItsFirstRunEndsWithTheAnswerToItsOwner(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2)
	bot := createBot(phone, h, "Scout")
	home := botChatOpens(phone, bot)
	phone.WaitFor("the created notice", func(m Message) bool {
		return m.Type == "agent.stream" && m.AgentID == home && m.Item.Kind == "notice" && strings.Contains(m.Raw, `"text":"Bot created","created":true`)
	})
	waitBot(phone, "the kickoff answered", bot, func(b proto.BotInfo) bool { return b.Kickoff == proto.KickoffReplied && b.FirstRun })
	for _, c := range botTimeline(phone, "kicked", map[string]any{"botId": bot}).Chats {
		for _, it := range c.Items {
			if it.Kind == "user" {
				t.Fatalf("the kickoff shows as the owner's message: %+v", it)
			}
		}
	}
	phone.Prompt(home, "hello")
	waitBot(phone, "the first run over", bot, func(b proto.BotInfo) bool { return !b.FirstRun })
}
