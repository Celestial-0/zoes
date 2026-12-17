package proto

import (
	"encoding/json"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/bots"
)

// A session's bot summary shows the bot's role, name and id.
func TestABotSummaryShowsTheBotsOwnNameAndID(t *testing.T) {
	got := BotOf(&bots.Bot{Role: "tech-lead", Name: "Ada", ID: "bot_a"})
	if got.Name != "Ada" || got.Role != "tech-lead" || got.ID != "bot_a" {
		t.Fatalf("BotOf = %+v, want Ada (bot_a) as tech-lead", got)
	}
	if raw, _ := json.Marshal(got); !strings.Contains(string(raw), `"botId":"bot_a"`) {
		t.Fatalf("summary.bot = %s, want botId", raw)
	}
	if BotOf(nil) != nil {
		t.Fatal("BotOf(nil) is not nil")
	}
}

// pocketd offers bots.v2.
func TestServerCapsOfferBotsV2(t *testing.T) {
	if !slices.Contains(ServerCaps, CapBotsV2) {
		t.Fatalf("ServerCaps = %v, want %s", ServerCaps, CapBotsV2)
	}
}

// A group with no members is sent with an empty array, never null, which clients refuse.
func TestAGroupWithNoMembersIsSentWithAnEmptyList(t *testing.T) {
	got, err := json.Marshal(NewGroupList([]GroupInfo{{ID: "g1", Name: "Scouts", CreatedAt: 1}}))
	if err != nil {
		t.Fatal(err)
	}
	want := `{"type":"group.list","groups":[{"id":"g1","name":"Scouts","githubIdentity":"","members":[],"createdAt":1}]}`
	if string(got) != want {
		t.Fatalf("group.list = %s, want %s", got, want)
	}
}

// The hand-off codes are botstore's strings, so a client compares them with its own constants.
func TestTheHandOffCodesAreTheWireStrings(t *testing.T) {
	if CodeNotAMember != "not_a_member" || CodeChainTooDeep != "chain_too_deep" || CodeChainLoop != "chain_loop" {
		t.Fatalf("codes = %q %q %q", CodeNotAMember, CodeChainTooDeep, CodeChainLoop)
	}
}

// A kickoff is BotKickoff alone or with a brief; an owner's message that only starts with it is the owner's.
func TestOnlyAKickoffOrAKickoffWithABriefIsAKickoff(t *testing.T) {
	for text, want := range map[string]bool{
		KickoffPrompt(""):                           true,
		KickoffPrompt(BotBrief("PM", "Say hi.")):    true,
		BotKickoff + " Also, what's up?":            false,
		BotKickoff + "\n\nWhat did you just do?":    false,
		BotKickoff + "\n\nPM made you and says:":    false,
		"Hi. " + KickoffPrompt(BotBrief("PM", "x")): false,
	} {
		if got := IsBotKickoff(text); got != want {
			t.Errorf("IsBotKickoff(%q) = %v, want %v", text, got, want)
		}
	}
}
