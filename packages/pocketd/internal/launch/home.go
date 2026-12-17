package launch

import (
	"context"
	"errors"
	"log"
	"sync"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// homeLocks holds a lock per bot id, so two opens of one bot start one home chat.
var homeLocks sync.Map

// HomeChat is a bot's Home chat: its agent and terminal, and whether this call started it.
type HomeChat struct {
	AgentID, TerminalID string
	Started             bool
}

// RemoteHomes opens the Home chats of the bots that run on a linked host (Bot.RunsOn).
type RemoteHomes interface {
	// Open ships bot b to its host and opens its Home chat there, through group: the chat's tagged session id.
	Open(b botstore.Bot, group string) (agent string, err error)
	// Live says the Home chat agent opened on a host hasn't closed. A host that went offline keeps it live: its work
	// waits there for the host.
	Live(agent string) bool
	// Close closes chat agent on its host, without waiting for it.
	Close(agent string)
}

var errNoHosts = errors.New("Linked hosts are off on this computer")

// lockHome holds bot id's open lock until the returned func runs, so nothing else opens or ends its Home chat meanwhile.
func lockHome(id string) func() {
	lock, _ := homeLocks.LoadOrStore(id, &sync.Mutex{})
	lock.(*sync.Mutex).Lock()
	return lock.(*sync.Mutex).Unlock
}

// Home is bot id's Home chat: a live one stays, else start runs a new chat that becomes the bot's Home chat. group
// is the group it is opened through ("" for none), so the run's GitHub identity resolves through it.
func (l *Launcher) Home(id, group string, start func(proto.LaunchSpec) Result) (HomeChat, error) {
	defer lockHome(id)()
	return l.home(id, group, start)
}

// home is Home with the bot's open lock held.
func (l *Launcher) home(id, group string, start func(proto.LaunchSpec) Result) (HomeChat, error) {
	b, err := l.Bots.Store.Bot(id)
	if err != nil {
		return HomeChat{}, err
	}
	return l.openHome(b, group, start)
}

func (l *Launcher) openHome(b botstore.Bot, group string, start func(proto.LaunchSpec) Result) (HomeChat, error) {
	id := b.ID
	if b.RunsOn != "" {
		return l.remoteHome(b, group, start)
	}
	if l.LiveHome(b) {
		a, _ := l.agentIn(b.Terminal)
		return HomeChat{AgentID: a.ID, TerminalID: b.Terminal}, nil
	}
	spec := HomeSpec(b, l.BotFolder(b), group)
	kicks := spec.Prompt == proto.KickoffPrompt(b.Brief)
	if kicks {
		if err := l.Bots.Store.SetKickoff(b.ID, botstore.KickoffStarting, ""); err != nil {
			return HomeChat{}, err
		}
	}
	r := start(spec)
	if r.Err != nil {
		if kicks {
			if err := l.Bots.Store.SetKickoff(b.ID, botstore.KickoffStartFailed, r.Err.Message); err != nil {
				log.Printf("bots: recording %s's kickoff: %v", b.ID, err)
			}
		}
		return HomeChat{}, r.Err
	}
	if err := l.Bots.Store.SetHome(b.ID, "", r.TerminalID, ""); errors.Is(err, botstore.ErrUnknown) {
		// Its owner moved the bot meanwhile.
		l.closeTerminal(r.TerminalID)
		return l.home(id, group, start)
	} else if err != nil {
		return HomeChat{}, err
	}
	if kicks {
		if err := l.Bots.Store.KickoffSent(b.ID); err != nil {
			return HomeChat{}, err
		}
	}
	if spec.Prompt != "" {
		// The chat reads idle until its first turn shows, so a hand-off sent now would go out beside that turn.
		if a, err := l.d.Agents.Get(r.AgentID); err == nil {
			a.AwaitStart(context.Background(), 0, firstTurnShows)
		}
	}
	return HomeChat{AgentID: r.AgentID, TerminalID: r.TerminalID, Started: true}, nil
}

// firstTurnShows is how long a new Home chat waits for the agent to say its first turn began.
const firstTurnShows = 2 * time.Second

// remoteHome is home for bot b on the host it runs on.
func (l *Launcher) remoteHome(b botstore.Bot, group string, start func(proto.LaunchSpec) Result) (HomeChat, error) {
	if l.Remote == nil {
		return HomeChat{}, errNoHosts
	}
	if l.LiveHome(b) {
		return HomeChat{AgentID: b.RemoteHome}, nil
	}
	agent, err := l.Remote.Open(b, group)
	if err != nil {
		return HomeChat{}, err
	}
	if err := l.Bots.Store.SetHome(b.ID, b.RunsOn, "", agent); errors.Is(err, botstore.ErrUnknown) {
		l.Remote.Close(agent)
		return l.home(b.ID, group, start)
	} else if err != nil {
		return HomeChat{}, err
	}
	if homed := l.Bots.Store.Homed; homed != nil {
		homed(b.ID, agent)
	}
	return HomeChat{AgentID: agent, Started: true}, nil
}

func (l *Launcher) closeTerminal(id string) {
	if l.d == nil || id == "" {
		return
	}
	if t := l.d.Terminals.Get(id); t != nil {
		t.Close()
	}
}

// LiveHome says bot b's Home chat is running: here, or on the host it runs on.
func (l *Launcher) LiveHome(b botstore.Bot) bool {
	if b.RunsOn != "" {
		return b.RemoteHome != "" && l.Remote != nil && l.Remote.Live(b.RemoteHome)
	}
	return b.Terminal != "" && l.d != nil && l.d.Terminals != nil && l.d.Terminals.Get(b.Terminal) != nil
}

// Renew starts the Home chat that follows the one was, the bot as the caller read it, has; the caller closes that old
// one. A Home chat opened since then is already the one that follows, and an old one whose successor fails to start
// stays the bot's Home. It holds the bot's open lock, so no open in between finds the old chat.
func (l *Launcher) Renew(was botstore.Bot, group string, start func(proto.LaunchSpec) Result) (HomeChat, error) {
	defer lockHome(was.ID)()
	b, err := l.Bots.Store.Bot(was.ID)
	if err != nil {
		return HomeChat{}, err
	}
	if b.RunsOn != was.RunsOn || b.Terminal != was.Terminal || b.RemoteHome != was.RemoteHome {
		return l.home(b.ID, group, start)
	}
	// Keep the old Home visible until the replacement has a terminal to publish.
	b.Terminal, b.RemoteHome = "", ""
	return l.openHome(b, group, start)
}

// BotFolder is where bot b's home chat runs: always its own folder state/bots/<id>, with no checkout of a repo, so a
// Home chat never edits the owner's working copy. Code work goes to a worker, which gets its own worktree.
func (l *Launcher) BotFolder(b botstore.Bot) string {
	return l.Bots.Store.Dir(b.ID)
}

// HomeSpec is the launch of bot b's home chat in folder, opened through group ("" for none): a chat on b's harness
// that runs as b at b's access. A first-run bot whose kickoff wasn't answered opens with the kickoff turn; any other
// waits for its owner.
func HomeSpec(b botstore.Bot, folder, group string) proto.LaunchSpec {
	prompt := ""
	if b.FirstRun && b.Kickoff != botstore.KickoffReplied {
		prompt = proto.KickoffPrompt(b.Brief)
	}
	return proto.LaunchSpec{Project: folder, Checkout: proto.Checkout{Worktree: folder}, Provider: b.Harness(),
		Access: b.Access, Prompt: prompt, Chat: true,
		Bot: &bots.Bot{Role: b.TemplateKey, ID: b.ID, Name: b.Name, Kind: botstore.KindChat, Approver: botstore.Owner, Group: group}}
}
