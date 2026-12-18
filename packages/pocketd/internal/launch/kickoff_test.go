package launch

import (
	"strings"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/hub"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

var created = proto.Item{Kind: "notice", Text: "Bot created", Created: true}

func said(kind, text string) proto.Item { return proto.Item{Kind: kind, Text: text} }

// firstRunChat is a bot in its first run, its kickoff sent, with its Home chat bound to terminal t1 and started on
// the preamble it has now.
func firstRunChat(t *testing.T) (Bots, *botstore.Store, botstore.Bot) {
	t.Helper()
	b, s := storeBots(t)
	r := mustBot(t, s, botstore.Bot{Name: "SEO", Access: "auto", FirstRun: true})
	_, run := launched(t, b, s, &bots.Bot{ID: r.ID, Kind: botstore.KindChat}, "auto")
	if err := s.Bind(run.ID, "t1", "a1"); err != nil {
		t.Fatal(err)
	}
	if err := s.SetBotTerminal(r.ID, "t1"); err != nil {
		t.Fatal(err)
	}
	if err := b.started(run.ID); err != nil {
		t.Fatal(err)
	}
	if err := s.SetKickoff(r.ID, botstore.KickoffRunning, ""); err != nil {
		t.Fatal(err)
	}
	return b, s, r
}

func botNow(t *testing.T, s *botstore.Store, id string) botstore.Bot {
	t.Helper()
	b, err := s.Bot(id)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

// The kickoff turn's greeting marks it answered; the first run lasts until the owner's first message is answered,
// and then the chat is told the first-run rules are gone.
func TestTheFirstRunEndsWhenTheOwnersFirstMessageIsAnswered(t *testing.T) {
	b, s, r := firstRunChat(t)
	kicked := []proto.Item{created, said("assistant", "Hi! What should I start on?")}
	if err := b.turnEnded("t1", kicked, true, true); err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.Kickoff != botstore.KickoffReplied || !got.FirstRun {
		t.Fatalf("after the kickoff: kickoff %q, first run %v", got.Kickoff, got.FirstRun)
	}
	asked := append(kicked, said("user", "Watch example.com's ranking"))
	if err := b.turnEnded("t1", asked, true, true); err != nil {
		t.Fatal(err)
	}
	if !botNow(t, s, r.ID).FirstRun {
		t.Fatal("a turn that ended with no answer to the owner ended the first run")
	}
	if err := b.turnEnded("t1", append(asked, said("assistant", "example.com is 4th for 'widgets'.")), true, true); err != nil {
		t.Fatal(err)
	}
	if botNow(t, s, r.ID).FirstRun {
		t.Fatal("the first run outlived the answer to the owner's first message")
	}
	if got := b.TurnPrefix("t1"); !strings.Contains(got, "No longer part of your instructions: Your first run.") {
		t.Fatalf("the chat was told %q", got)
	}
}

// A copy of a bot taken once its turn ended, as its owner's computer takes one, has its first run over: the daemon
// reports the chat idle only after TurnEnded, which doesn't wait for a Home that is opening the chat.
func TestABotCopiedAfterItsFirstTurnsEndHasItsFirstRunOver(t *testing.T) {
	b, s, r := firstRunChat(t)
	l := &Launcher{Bots: b}
	a := agent.NewRegistry(hub.New()).Add("a1", "/w", "claude", nil)
	a.Record(timeline.Event{Kind: "user", Text: "Watch example.com's ranking"})
	a.Record(timeline.Event{Kind: "assistant_text", Text: "example.com is 4th for 'widgets'."})

	opening := lockHome(r.ID)
	returned := make(chan struct{})
	go func() {
		l.TurnEnded("t1", a)
		close(returned)
	}()
	select {
	case <-returned:
	case <-time.After(5 * time.Second):
		t.Fatal("TurnEnded waited for the bot's Home chat to open")
	}
	opening()
	l.Judged(r.ID)
	if botNow(t, s, r.ID).FirstRun {
		t.Fatal("the first run outlived the judgment of the turn that answered the owner")
	}
}

// What the transcript shows after the turn ended is judged once settled, and a copy taken meanwhile waits for it.
func TestABotCopiedWhileItsFirstRunMayStillEndWaitsForTheSettledJudgment(t *testing.T) {
	b, s, r := firstRunChat(t)
	was := kickoffSettle
	kickoffSettle = 300 * time.Millisecond
	t.Cleanup(func() { kickoffSettle = was })
	l := &Launcher{Bots: b}
	a := agent.NewRegistry(hub.New()).Add("a1", "/w", "claude", nil)
	a.Record(timeline.Event{Kind: "assistant_text", Text: "example.com is 4th for 'widgets'."})
	l.TurnEnded("t1", a)
	a.Record(timeline.Event{Kind: "user", Text: "Watch example.com's ranking"})
	a.Record(timeline.Event{Kind: "assistant_text", Text: "Watching."})

	l.Judged(r.ID)
	if botNow(t, s, r.ID).FirstRun {
		t.Fatal("the copy was taken before the settled judgment")
	}
}

// A kickoff turn that ends with nothing said fails, once settled, with the error it showed, or says the harness gave
// no reply; one whose harness never attached failed to start.
func TestAKickoffWithNoReplyFailsWithItsReason(t *testing.T) {
	b, s, r := firstRunChat(t)
	if err := b.turnEnded("t1", []proto.Item{created, {Kind: "result", Error: "Invalid API key · Please run /login"}}, true, true); err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.Kickoff != botstore.KickoffNoReply || got.KickoffError != "Invalid API key · Please run /login" {
		t.Fatalf("kickoff %q, %q", got.Kickoff, got.KickoffError)
	}
	_ = s.SetKickoff(r.ID, botstore.KickoffRunning, "")
	if err := b.turnEnded("t1", []proto.Item{created}, true, false); err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.Kickoff != botstore.KickoffRunning {
		t.Fatalf("a turn not yet settled failed its kickoff: %q", got.Kickoff)
	}
	if err := b.turnEnded("t1", []proto.Item{created}, true, true); err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.KickoffError != "Claude Code ended its first turn without a reply" {
		t.Fatalf("kickoff %q, %q", got.Kickoff, got.KickoffError)
	}
	_ = s.SetKickoff(r.ID, botstore.KickoffRunning, "")
	if err := b.turnEnded("t1", []proto.Item{created, {Kind: "error", Error: "Claude Code didn't start: not logged in"}}, false, true); err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.Kickoff != botstore.KickoffStartFailed || got.KickoffError != "Claude Code didn't start: not logged in" {
		t.Fatalf("kickoff %q, %q", got.Kickoff, got.KickoffError)
	}
}

// The end of a chat a retried kickoff replaced says nothing of the retry, not even while the retry is still starting.
func TestAReplacedChatsEndLeavesTheRetriedKickoffAlone(t *testing.T) {
	b, s, r := firstRunChat(t)
	opened := lockHome(r.ID)
	if err := s.SetBotTerminal(r.ID, ""); err != nil {
		t.Fatal(err)
	}
	judged := make(chan error)
	go func() { judged <- b.turnEnded("t1", []proto.Item{created}, false, true) }()
	if err := s.SetBotTerminal(r.ID, "t2"); err != nil {
		t.Fatal(err)
	}
	opened()
	if err := <-judged; err != nil {
		t.Fatal(err)
	}
	if got := botNow(t, s, r.ID); got.Kickoff != botstore.KickoffRunning {
		t.Fatalf("the replaced chat left the retry at %q, %q", got.Kickoff, got.KickoffError)
	}
}

// A hand-off, wake or question in the chat is no message of the owner's: answering it ends no first run.
func TestAnswersToTurnsPocketdSentEndNoFirstRun(t *testing.T) {
	b, s, r := firstRunChat(t)
	items := []proto.Item{created, said("assistant", "Hi!"), {Kind: "user", Text: "Review PR 7", Origin: "handoff"}, said("assistant", "Done.")}
	if err := b.turnEnded("t1", items, true, true); err != nil {
		t.Fatal(err)
	}
	if !botNow(t, s, r.ID).FirstRun {
		t.Fatal("a hand-off's answer ended the first run")
	}
}

// An open retries a failed kickoff once; one still running, or answered, isn't retried.
func TestAnOpenRetriesAFailedKickoffOnce(t *testing.T) {
	var l Launcher
	b := botstore.Bot{ID: "bot_seo", FirstRun: true, Kickoff: botstore.KickoffRunning}
	if l.RetriesOnOpen(b) {
		t.Fatal("retried a kickoff still running")
	}
	b.Kickoff = botstore.KickoffNoReply
	if !l.RetriesOnOpen(b) || l.RetriesOnOpen(b) {
		t.Fatal("a failed kickoff wasn't retried exactly once")
	}
}

// The first-run rules are in the preamble of a first-run bot's own chat only, and quote the kickoff turn they answer.
func TestTheFirstRunRulesAreInAFirstRunBotsChatPreambleOnly(t *testing.T) {
	in := bots.PreambleInput{Bot: botstore.Bot{Name: "SEO", FirstRun: true}, Run: botstore.Run{Kind: botstore.KindChat}}
	rules := bots.Preamble(in)
	if !strings.Contains(rules, "## Your first run") || !strings.Contains(rules, `"`+proto.BotKickoff+`"`) {
		t.Fatalf("a first-run chat's preamble:\n%s", rules)
	}
	for _, want := range []string{"zoes_thread_read", "AskUserQuestion", "use English"} {
		if !strings.Contains(rules, want) {
			t.Errorf("the kickoff rule doesn't name %q, so the bot greets without reading its owner's sessions", want)
		}
	}
	if strings.Contains(rules, "Vietnamese") {
		t.Error("the kickoff rule binds the greeting to Vietnamese")
	}
	for _, kind := range []string{botstore.KindWorker, botstore.KindDelegated, botstore.KindAutomation} {
		in.Run.Kind = kind
		if strings.Contains(bots.Preamble(in), "## Your first run") {
			t.Errorf("a %s run hears the first-run rules", kind)
		}
	}
	in.Bot.FirstRun, in.Run.Kind = false, botstore.KindChat
	if strings.Contains(bots.Preamble(in), "## Your first run") {
		t.Error("a bot past its first run hears the first-run rules")
	}
}

func TestDuplicateKickoffDoesNotReplaceTheGreeting(t *testing.T) {
	b, s, r := firstRunChat(t)
	l := Launcher{Bots: b}
	for _, state := range []string{botstore.KickoffStarting, botstore.KickoffRunning, botstore.KickoffReplied} {
		if err := s.SetKickoff(r.ID, state, ""); err != nil {
			t.Fatal(err)
		}
		if err := l.Kickoff(r.ID, "", func(proto.LaunchSpec) Result {
			t.Fatal("duplicate greeting")
			return Result{}
		}); err != nil {
			t.Fatal(err)
		}
		if botNow(t, s, r.ID).Terminal != "t1" {
			t.Fatal("replaced home")
		}
	}
}
