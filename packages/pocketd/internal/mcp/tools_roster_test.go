package mcp

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

// list_bots names every bot on the host, groups or not, each with its soul's first paragraph; a session that is no
// bot is refused.
func TestListBotsNamesEveryBotOnTheHostWithTheFirstParagraphOfItsSoul(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	if sc, isErr := f.call(t, "list_bots", `{}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("a session that is no bot = %v (error %v), want %s", sc, isErr, orch.CodeForbidden)
	}
	if _, err := store.CreateBot(botstore.Bot{Name: "QA"}, []byte("# QA\n\nYou test the app\nand file bugs.\n\n## How\n\nPlaywright."), nil, 1); err != nil {
		t.Fatal(err)
	}
	asBot(f, pm)
	got := f.ok(t, "list_bots", `{}`)
	want := "[map[about:soul of PM name:PM] map[about:You test the app and file bugs. name:QA]]"
	if s := fmt.Sprint(got["bots"]); s != want {
		t.Fatalf("bots = %s, want %s", s, want)
	}
}

// new_chat from the bot's own Home chat ends that chat after the turn and tells the bot to say goodbye in one line.
func TestNewChatFromTheBotsHomeChatEndsItAndSaysGoodbyeInOneLine(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	if err := store.SetBotTerminal(pm.ID, f.host.parent.TerminalID); err != nil {
		t.Fatal(err)
	}
	asBot(f, pm)
	got := f.ok(t, "new_chat", `{}`)
	if next := fmt.Sprint(got["next"]); got["ending"] != true || !containsAll(next, "after this turn", "goodbye", "one line") {
		t.Fatalf("reply %v", got)
	}
	if !slices.Equal(f.host.endedHomes, []string{pm.ID}) {
		t.Fatalf("ended %v, want %s's Home chat", f.host.endedHomes, pm.ID)
	}
}

// Only the bot's Home chat starts fresh: a chat in another terminal, a hand-off run, a worker or a session that is
// no bot is refused, and no Home chat ends.
func TestNewChatFromAnythingButTheBotsOwnHomeChatIsRefused(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	if sc, isErr := f.call(t, "new_chat", `{}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("no bot = %v (error %v)", sc, isErr)
	}
	if err := store.SetBotTerminal(pm.ID, "t-home"); err != nil {
		t.Fatal(err)
	}
	asBot(f, pm)
	if sc, isErr := f.call(t, "new_chat", `{}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("a chat outside the Home terminal = %v (error %v)", sc, isErr)
	}
	if err := store.SetBotTerminal(pm.ID, f.host.parent.TerminalID); err != nil {
		t.Fatal(err)
	}
	for _, kind := range []string{botstore.KindDelegated, botstore.KindWorker, botstore.KindAutomation} {
		botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_x", BotID: pm.ID, Kind: kind, Chain: []string{pm.ID}}})
		if sc, isErr := f.call(t, "new_chat", `{}`); !isErr || errorCode(sc) != orch.CodeForbidden {
			t.Fatalf("%s run = %v (error %v)", kind, sc, isErr)
		}
	}
	if len(f.host.endedHomes) != 0 {
		t.Fatalf("ended %v", f.host.endedHomes)
	}
}

func containsAll(s string, parts ...string) bool {
	for _, p := range parts {
		if !strings.Contains(s, p) {
			return false
		}
	}
	return true
}
