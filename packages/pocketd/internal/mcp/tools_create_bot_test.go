package mcp

import (
	"strings"
	"testing"

	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// A bot's create_bot makes the bot with its brief, and its skills as skill folders the owner has yet to approve.
func TestABotMakesABotWhoseSkillsWaitForTheOwner(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	sc := f.ok(t, "create_bot", `{"name":"SEO","soul":"You audit the site.","firstMessage":"Say hi.","skills":[{"name":"audit-checklist","body":"# Audit"}]}`)
	id, _ := sc["botId"].(string)
	b, err := store.Bot(id)
	if err != nil || b.Name != "SEO" || b.Brief != proto.BotBrief("PM", "Say hi.") {
		t.Fatalf("bot = %+v, %v", b, err)
	}
	skills, err := store.Skills(id)
	if err != nil || len(skills) != 1 || skills[0].Name != "audit-checklist" || skills[0].Approved {
		t.Fatalf("skills = %+v, %v; want audit-checklist, not approved", skills, err)
	}
}

// A skill named as no skill folder can be is refused as invalid, and no bot is made.
func TestABotMakesNoBotWithABadSkill(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	args := `{"name":"SEO","soul":"x","firstMessage":"y","skills":[{"name":"../escape","body":"x"}]}`
	if sc, isErr := f.call(t, "create_bot", args); !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("%s = %v, want %s", args, sc, orch.CodeInvalid)
	}
	if bs, _ := store.Bots(); len(bs) != 1 {
		t.Fatalf("bots = %d, want only PM", len(bs))
	}
}

// A bot makes bots, never a group: groups are the owner's to make.
func TestABotMakesNoGroup(t *testing.T) {
	for _, list := range botToolLists {
		for _, tool := range list() {
			if strings.Contains(tool.Name, "group") {
				t.Errorf("bots still have %s", tool.Name)
			}
		}
	}
}
