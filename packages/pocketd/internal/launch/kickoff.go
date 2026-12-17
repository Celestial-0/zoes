package launch

import (
	"cmp"
	"errors"
	"log"
	"math"
	"strings"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

var errNoKickoff = errors.New("This bot's first run is over")

// Kickoff starts bot id's Home chat afresh with its kickoff turn, through group: when the bot is made, and when its
// owner, or the first open after it failed, retries a kickoff. A chat it replaces is closed.
func (l *Launcher) Kickoff(id, group string, start func(proto.LaunchSpec) Result) error {
	if l.Bots.Store == nil {
		return errNoKickoff
	}
	b, err := l.Bots.Store.Bot(id)
	if err != nil {
		return err
	}
	if !b.FirstRun || b.RunsOn != "" {
		return errNoKickoff
	}
	// Opening a just-created bot can already have started its first turn.
	if b.Kickoff == botstore.KickoffReplied || b.Kickoff == botstore.KickoffRunning || b.Kickoff == botstore.KickoffStarting {
		return nil
	}
	home, err := l.Renew(b, group, start)
	if err != nil {
		return err
	}
	if b.Terminal != home.TerminalID {
		l.closeTerminal(b.Terminal)
	}
	return nil
}

// RetriesOnOpen says whether opening bot b retries its kickoff: one that failed, on the first open after it did in
// this pocketd's run.
func (l *Launcher) RetriesOnOpen(b botstore.Bot) bool {
	if !b.FirstRun || b.Kickoff != botstore.KickoffNoReply && b.Kickoff != botstore.KickoffStartFailed {
		return false
	}
	_, done := l.retried.LoadOrStore(b.ID, true)
	return !done
}

// kickoffSettle is how long after a turn ends it is judged again: claude's stream drafts the reply before the turn
// ends, but its transcript may write the owner's prompt after.
var kickoffSettle = 2 * time.Second

// TurnEnded judges a turn that ended in the chat in terminal at once, so a reply already drafted counts before the
// owner's next message, and again once it settled, when a kickoff with no reply fails: serve sets
// Daemon.OnTurnEnded to it. It returns with those judgments noted for Judged, so the daemon calls it before it
// reports the chat idle.
func (l *Launcher) TurnEnded(terminal string, a *agent.Agent) {
	if l.Bots.Store == nil {
		return
	}
	judge := func(settled bool) {
		items, _ := a.Timeline.Page(0, math.MaxInt)
		if err := l.Bots.turnEnded(terminal, items, a.Summary().Attached, settled); err != nil {
			log.Printf("bots: judging a turn of %s: %v", terminal, err)
		}
	}
	first, settled := make(chan struct{}), make(chan struct{})
	if run, err := l.Bots.Store.RunOfTerminal(terminal); err == nil && run.Kind == botstore.KindChat {
		l.judging.Store(run.BotID, [2]chan struct{}{first, settled})
	}
	go func() {
		defer close(first)
		judge(false)
	}()
	time.AfterFunc(kickoffSettle, func() {
		defer close(settled)
		judge(true)
	})
}

// Judged waits until the turns that ended in bot id's Home chat have been judged, for as long as its first run lasts:
// a copy of the bot taken before then can tell the first run is over later than it is. The second judgment, after
// kickoffSettle, waits only for a first run the first didn't end.
func (l *Launcher) Judged(id string) {
	v, ok := l.judging.Load(id)
	if !ok || l.Bots.Store == nil {
		return
	}
	for _, done := range v.([2]chan struct{}) {
		<-done
		if b, err := l.Bots.Store.Bot(id); err != nil || !b.FirstRun {
			return
		}
	}
}

// turnEnded is TurnEnded for the Home chat of a bot in its first run, with the chat's items and whether its harness
// is still attached: the kickoff turn was answered or, once settled, failed; and the turn answering the owner's
// first message ends the first run, which takes the first-run rules out of the bot's preamble.
func (bs Bots) turnEnded(terminal string, items []proto.Item, attached, settled bool) error {
	run, err := bs.Store.RunOfTerminal(terminal)
	if err != nil || run.Kind != botstore.KindChat {
		return nil
	}
	// A kickoff being retried is still starting its chat: wait to know which chat is the bot's.
	defer lockHome(run.BotID)()
	b, err := bs.Store.Bot(run.BotID)
	if err != nil || !b.FirstRun {
		return err
	}
	t := judge(items)
	if b.Terminal == terminal && (b.Kickoff == botstore.KickoffStarting || b.Kickoff == botstore.KickoffRunning) && (t.replied || settled) {
		state, why := botstore.KickoffReplied, ""
		if !t.replied {
			state, why = botstore.KickoffNoReply, cmp.Or(t.why, providers.Get(b.Harness()).Name+" ended its first turn without a reply")
			if !attached {
				state = botstore.KickoffStartFailed
			}
		}
		if err := bs.Store.SetKickoff(b.ID, state, why); err != nil {
			return err
		}
	}
	if !t.ownerAnswered {
		return nil
	}
	if err := bs.Store.EndFirstRun(b.ID); err != nil {
		return err
	}
	if f := bs.preamble(run); f != nil {
		return f
	}
	return bs.noteChanges(run.ID)
}

// turn is what a first-run bot's Home chat shows: whether the bot answered its last kickoff, or why not, and
// whether it answered a message of the owner's.
type turn struct {
	replied, ownerAnswered bool
	why                    string
}

func judge(items []proto.Item) turn {
	var t turn
	kick, owner := -1, -1
	for i, it := range items {
		switch {
		case it.Kind == "notice" && it.Created:
			kick, t = i, turn{ownerAnswered: t.ownerAnswered}
		case it.Kind == "assistant" && strings.TrimSpace(it.Text) != "":
			t.replied = t.replied || kick >= 0
			t.ownerAnswered = t.ownerAnswered || owner >= 0
		case it.Kind == "user" && it.Origin == "" && owner < 0:
			owner = i
		case it.Error != "" && it.Error != "interrupted" && kick >= 0 && !t.replied:
			t.why = it.Error
		}
	}
	return t
}
