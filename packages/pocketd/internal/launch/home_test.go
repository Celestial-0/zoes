package launch

import (
	"path/filepath"
	"reflect"
	"slices"
	"testing"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

func TestABotsHomeChatRunsAsTheBotInItsFolderAtItsAccess(t *testing.T) {
	b := botstore.Bot{ID: "bot_scout", Name: "Scout", TemplateKey: "qa", Access: "edits"}
	spec := HomeSpec(b, "/p", "")
	if spec.Project != "/p" || spec.Checkout.Worktree != "/p" || !spec.Chat || spec.Access != "edits" || spec.Prompt != "" || spec.Provider != "claude" {
		t.Fatalf("spec = %+v; a bot past setup waits for its owner, with no first turn", spec)
	}
	b.FirstRun = true
	if first := HomeSpec(b, "/p", ""); first.Prompt != proto.BotKickoff {
		t.Fatalf("a first-run bot's new chat prompt = %q, want the kickoff turn", first.Prompt)
	}
	b.Kickoff = botstore.KickoffReplied
	if again := HomeSpec(b, "/p", ""); again.Prompt != "" {
		t.Fatalf("a bot that answered its kickoff opens a new chat with %q, want no first turn", again.Prompt)
	}
	b.FirstRun = false
	want := bots.Bot{Role: "qa", ID: "bot_scout", Name: "Scout", Kind: botstore.KindChat, Approver: botstore.Owner}
	if spec.Bot == nil || !reflect.DeepEqual(*spec.Bot, want) {
		t.Fatalf("bot = %+v", spec.Bot)
	}
	if through := HomeSpec(b, "/p", "grp_seo"); through.Bot == nil || through.Bot.Group != "grp_seo" {
		t.Fatalf("opened through a group = %+v", through.Bot)
	}
}

func TestABotOfNoProjectOpensItsHomeChatInItsOwnFolder(t *testing.T) {
	state := filepath.Join(t.TempDir(), "state")
	l := &Launcher{Bots: Bots{Store: botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), state, nil)}} // no registry: no project is listed
	if got, want := l.BotFolder(botstore.Bot{ID: "bot_seo", Name: "SEO watcher"}), botstore.BotDir(state, "bot_seo"); got != want {
		t.Fatalf("folder = %q, want %q", got, want)
	}
	if got, want := l.BotFolder(botstore.Bot{ID: "bot_gone", Name: "Gone", Project: "p_not_listed"}), botstore.BotDir(state, "bot_gone"); got != want {
		t.Fatalf("a project no longer listed = %q, want %q", got, want)
	}
}

// A bot with a listed project opens its Home chat in its own folder too: the project's main checkout is the owner's
// working copy, which no bot edits. Code work goes to a worker, which gets its own worktree of the project.
func TestABotWithAProjectStillOpensItsHomeChatInItsOwnFolder(t *testing.T) {
	checkout := t.TempDir()
	state := filepath.Join(t.TempDir(), "state")
	l := launcher(t, `["`+checkout+`"]`)
	l.Bots = Bots{Store: botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), state, nil)}
	id := l.reg.Load().Repos[checkout].ID
	if id == "" {
		t.Fatalf("the listed project %q has no id", checkout)
	}
	if got, want := l.BotFolder(botstore.Bot{ID: "bot_dev", Name: "Dev", Project: id}), botstore.BotDir(state, "bot_dev"); got != want {
		t.Fatalf("folder = %q, want %q; a Home chat never opens the owner's checkout %q", got, want, checkout)
	}
}

// hostHomes is RemoteHomes over funcs, with the chats it closed.
type hostHomes struct {
	open   func(b botstore.Bot) (string, error)
	closed []string
}

func (h *hostHomes) Open(b botstore.Bot, _ string) (string, error) { return h.open(b) }
func (h *hostHomes) Live(string) bool                              { return true }
func (h *hostHomes) Close(agent string)                            { h.closed = append(h.closed, agent) }

func moveTo(t *testing.T, s *botstore.Store, id, host string) {
	t.Helper()
	if _, err := s.UpdateBot(id, botstore.BotPatch{RunsOn: &host}); err != nil {
		t.Fatal(err)
	}
}

// A bot its owner moves while its Home chat opens gets the chat on the computer it was moved to; the one that opened
// on the computer it left is closed and is never its Home.
func TestAHomeChatThatOpensOnAComputerItsBotLeftIsDropped(t *testing.T) {
	for _, from := range []string{"", "box-a"} {
		b, s := storeBots(t)
		r := mustBot(t, s, botstore.Bot{Name: "QA", Access: "auto"})
		if from != "" {
			moveTo(t, s, r.ID, from)
		}
		var homed []string
		s.Homed = func(_, agent string) { homed = append(homed, agent) }
		there := &hostHomes{open: func(b botstore.Bot) (string, error) {
			if b.RunsOn == "box-a" {
				moveTo(t, s, r.ID, "box-b")
			}
			return b.RunsOn + "/home", nil
		}}
		l := &Launcher{Bots: b, Remote: there}
		home, err := l.Home(r.ID, "", func(proto.LaunchSpec) Result {
			moveTo(t, s, r.ID, "box-b")
			return Result{AgentID: "here", TerminalID: "t-here"}
		})
		if err != nil || home.AgentID != "box-b/home" {
			t.Fatalf("from %q: home %+v, %v", from, home, err)
		}
		if got := botNow(t, s, r.ID); got.RemoteHome != "box-b/home" || got.Terminal != "" {
			t.Errorf("from %q: the bot's Home is %q in terminal %q", from, got.RemoteHome, got.Terminal)
		}
		if !slices.Equal(homed, []string{"box-b/home"}) {
			t.Errorf("from %q: taken for its Homes: %q", from, homed)
		}
		if from != "" && !slices.Equal(there.closed, []string{"box-a/home"}) {
			t.Errorf("closed %q, want the chat on box-a", there.closed)
		}
	}
}
