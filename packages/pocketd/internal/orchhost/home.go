package orchhost

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"log"
	"time"

	"pocketd/internal/botwake"
	"pocketd/internal/hosts"
	"pocketd/internal/launch"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// homePoll is how often an ending Home chat is looked at until its turn is over.
const homePoll = 100 * time.Millisecond

// homeHeard is how long a Home chat's queue waits for the chat that follows it to be heard of.
const homeHeard = 3 * time.Second

// handoff finds the Home chat a hand-off goes to, opening one when the bot has none live. It sends nothing:
// delegation.started sends the hand-off's turn, which waits in the queue while the Home is in a turn.
func (h *Host) handoff(e orch.Effect) (map[string]any, error) {
	var p orch.HandoffPayload
	json.Unmarshal(e.Payload, &p)
	if h.Launcher == nil || h.Bots == nil {
		return nil, &orch.Failure{Code: orch.CodeUnavailable, Message: "This host runs no bots"}
	}
	home, err := h.Launcher.Home(p.BotID, p.Group, h.homeStarter(cmp.Or(p.TaskID, "handoff")))
	if err != nil {
		return nil, &orch.Failure{Code: orch.CodeUnavailable, Message: err.Error()}
	}
	if home.AgentID == "" {
		return nil, &orch.Failure{Code: orch.CodeUnavailable, Message: "The bot's chat is still starting; hand it again in a moment"}
	}
	return map[string]any{"childId": home.AgentID}, nil
}

// homeStarter starts a Home chat as the orchestrator does its launches, under key.
func (h *Host) homeStarter(key string) func(proto.LaunchSpec) launch.Result {
	if h.startHome != nil {
		return h.startHome
	}
	return func(spec proto.LaunchSpec) launch.Result {
		return h.Launcher.Create(launch.Who{Owner: true, Key: "orch"}, key, spec, func(string, string) {}, func(launch.Creating) {})
	}
}

// KickoffBot starts the kickoff turn of bot botID, just made, in a new Home chat.
func (h *Host) KickoffBot(botID string) error {
	if h.Launcher == nil {
		return errors.New("this host runs no bots")
	}
	return h.Launcher.Kickoff(botID, "", h.homeStarter("kickoff:"+botID))
}

// EndHome ends bot botID's Home chat once its current turn is over and opens the next one at once, so the bot
// always has one. It returns at once: the bot asks for it from that very turn. What the old chat still has queued,
// hand-offs included, moves to the new one.
func (h *Host) EndHome(ctx context.Context, botID string) error {
	return h.endHome(ctx, botID, nil)
}

// SwitchHarness is EndHome for a bot its owner just moved from harness from to harness to, when it has a live Home
// chat: the next one runs on to, and opens with a notice that says so, which a bot's linked host records itself. A bot
// with none starts on to when it next opens.
func (h *Host) SwitchHarness(botID, from, to string) {
	if h.Bots == nil || h.Launcher == nil {
		return
	}
	if b, err := h.Bots.Bot(botID); err != nil || !h.Launcher.LiveHome(b) {
		return
	}
	if err := h.endHome(context.Background(), botID, &proto.HarnessSwitch{From: from, To: to}); err != nil {
		log.Printf("orchhost: switching %s to %s: %v", botID, to, err)
	}
}

// MoveHome ends bot botID's Home chat old ("" for none) on the computer it was just moved from and opens the next on
// the one it runs on now, which takes what old held or had queued.
func (h *Host) MoveHome(botID, old string) {
	if h.Bots == nil || h.Launcher == nil {
		return
	}
	go h.renewHome(context.Background(), botID, old, nil, func() (launch.HomeChat, error) {
		return h.Launcher.Home(botID, "", h.homeStarter("home:"+botID))
	})
}

// endHome is EndHome, with the harness switch the next Home chat opens saying (nil for none).
func (h *Host) endHome(ctx context.Context, botID string, sw *proto.HarnessSwitch) error {
	if h.Launcher == nil || h.Bots == nil {
		return errors.New("this host runs no bots")
	}
	b, err := h.Bots.Bot(botID)
	if err != nil {
		return err
	}
	old := b.RemoteHome
	if b.RunsOn == "" {
		old = ""
		for _, s := range h.Registry.List() {
			if b.Terminal != "" && s.TerminalID == b.Terminal {
				old = s.ID
			}
		}
	}
	ctx = context.WithoutCancel(ctx)
	go func() {
		if hosts.Tagged(old) && !h.waitRemoteTurn(ctx, botID, old) {
			return
		}
		h.renewHome(ctx, botID, old, sw, func() (launch.HomeChat, error) {
			return h.Launcher.Renew(b, "", h.homeStarter("home:"+botID))
		})
	}()
	return nil
}

// waitRemoteTurn waits out the turn of bot botID's Home chat old on a linked host, as this computer mirrors it. false
// when old stopped being the bot's Home chat meanwhile: whatever replaced it needs no other.
func (h *Host) waitRemoteTurn(ctx context.Context, botID, old string) bool {
	for h.engine != nil {
		if b, err := h.Bots.Bot(botID); err != nil || b.RemoteHome != old {
			return false
		}
		if s, err := h.engine.Store().Session(old); err != nil || s == nil || !s.Busy() {
			break
		}
		select {
		case <-ctx.Done():
			return false
		case <-time.After(homePoll):
		}
	}
	return true
}

// renewHome waits out old's turn, opens the bot's next Home chat with sw's notice, moves old's queue there and closes old.
func (h *Host) renewHome(ctx context.Context, botID, old string, sw *proto.HarnessSwitch, next func() (launch.HomeChat, error)) {
	h.waitIdle(ctx, old)
	home, err := next()
	if err != nil {
		log.Printf("orchhost: new Home chat of %s: %v", botID, err)
		return
	}
	if sw != nil && home.AgentID != "" && !hosts.Tagged(home.AgentID) {
		if err := h.Record(home.AgentID, timeline.SwitchNotice(sw.From, sw.To)); err != nil {
			log.Printf("orchhost: noting the switch of %s: %v", botID, err)
		}
	}
	if old == "" || old == home.AgentID {
		return
	}
	for h.engine != nil && home.AgentID != "" {
		err := h.moveQueue(old, home.AgentID)
		if err == nil {
			break
		}
		if orch.AsFailure(err).Code != orch.CodeConflict {
			log.Printf("orchhost: %s stays open with its queue, which %s can't take: %v", old, home.AgentID, err)
			return
		}
		// A queued message is on its way to the old chat: let its turn run, then move the rest.
		time.Sleep(homePoll)
		h.waitIdle(ctx, old)
	}
	h.waitIdle(ctx, old)
	if hosts.Tagged(old) {
		// Its host may be gone: then the chat stays there, unsent to, and closes when the host is back.
		if err := h.forward(ctx, orch.Effect{Kind: orch.EffClose, Lane: old}); err != nil {
			log.Printf("orchhost: closing %s: %v", old, err)
		}
		return
	}
	a, err := h.Registry.Get(old)
	if err != nil {
		return
	}
	if d := a.Driver(); d != nil {
		d.Close()
	}
	if h.CloseTerminal != nil {
		h.CloseTerminal(a.Summary().TerminalID)
	}
}

// moveQueue moves what the Home chat old has queued to the one that follows it, next. One just opened on a host may
// take a moment to be heard of here.
func (h *Host) moveQueue(old, next string) error {
	for deadline := time.Now().Add(homeHeard); ; time.Sleep(homePoll) {
		_, err := h.engine.Dispatch(orch.NewCommand("", orch.CmdHomeMove, old, orch.TaskPayload{ChildID: next}))
		if err == nil || orch.AsFailure(err).Code != orch.CodeNotFound || time.Now().After(deadline) {
			return err
		}
	}
}

// open says session id is open: here, or on a host, whether or not the host is online now.
func (h *Host) open(id string) bool {
	if !hosts.Tagged(id) {
		_, err := h.Registry.Get(id)
		return err == nil
	}
	s, err := h.engine.Store().Session(id)
	return err == nil && s != nil && s.ClosedAt == 0 && s.Status != "closed"
}

// waitIdle returns once session id is in no turn, or is gone, or ctx ends.
func (h *Host) waitIdle(ctx context.Context, id string) {
	busy := h.homeBusy
	if busy == nil {
		busy = func(id string) bool {
			a, err := h.Registry.Get(id)
			if err != nil {
				return false
			}
			s := a.Summary().Status
			return s == "working" || s == "needsYou"
		}
	}
	for id != "" && busy(id) {
		select {
		case <-ctx.Done():
			return
		case <-time.After(homePoll):
		}
	}
}

// handoffFrom is the name of the bot that sent the hand-off turn p starts: the bot its task's parent session runs as.
// "" for any other turn, and for a hand-off from a session that is no bot. via says the same to the chat's clients.
func (h *Host) handoffFrom(p orch.TurnPayload) (name string, via *proto.Via) {
	if p.Origin != orch.OriginHandoff || len(p.Refs) == 0 || h.engine == nil || h.Bots == nil {
		return "", nil
	}
	ts, err := h.engine.Store().Delegations(`task_id = ?`, p.Refs[0])
	if err != nil || len(ts) == 0 {
		return "", nil
	}
	run, err := h.Bots.RunOfAgent(ts[0].ParentID)
	if err != nil {
		return "", nil
	}
	return h.botName(run.BotID), &proto.Via{Kind: proto.ViaHandoff, From: run.BotID, TaskID: ts[0].TaskID, Brief: ts[0].Brief}
}

// WakeBot queues text as a wake turn in bot botID's Home chat, opening one when it has none, and says where the turn
// went. The same key sent to the same chat again is not sent twice.
func (h *Host) WakeBot(botID, key, text string) (botwake.Sent, error) {
	if h.Launcher == nil || h.Bots == nil || h.engine == nil {
		return botwake.Sent{}, errors.New("this host runs no bots")
	}
	home, err := h.Launcher.Home(botID, "", h.homeStarter("wake:"+botID))
	if err != nil {
		return botwake.Sent{}, err
	}
	if home.AgentID == "" {
		return botwake.Sent{}, errors.New("the bot's chat is still starting")
	}
	var after int64
	if a, err := h.Registry.Get(home.AgentID); err == nil {
		_, after = a.Timeline.State()
	}
	r, err := h.engine.Dispatch(orch.NewCommand("wake_"+key+"_"+home.AgentID, orch.CmdMessageSend, home.AgentID,
		orch.SendPayload{Text: text, Mode: "queue", Origin: orch.OriginTicket}))
	if err != nil {
		return botwake.Sent{}, err
	}
	var queued struct{ EntryID string }
	json.Unmarshal(r.Result, &queued)
	return botwake.Sent{Agent: home.AgentID, After: after, Entry: queued.EntryID}, nil
}

// Release sends on what bot botID's chats held while it was paused. What a chat that has since ended held moves to
// the bot's Home chat.
func (h *Host) Release(botID string) {
	if h.engine == nil || h.Launcher == nil {
		return
	}
	chats, err := h.engine.Store().HomeChats(botID)
	if err != nil {
		log.Printf("orchhost: waking %s: %v", botID, err)
		return
	}
	for _, c := range chats {
		queued, err := h.engine.Store().Queue(c.ID, true)
		if err != nil || len(queued) == 0 {
			continue
		}
		if h.open(c.ID) {
			_, err = h.engine.Dispatch(orch.Command{Kind: orch.CmdQueueRelease, Session: c.ID})
		} else {
			home, openErr := h.Launcher.Home(botID, "", h.homeStarter("home:"+botID))
			if openErr != nil || home.AgentID == "" {
				log.Printf("orchhost: waking %s: no Home chat for what %s held: %v", botID, c.ID, openErr)
				continue
			}
			err = h.moveQueue(c.ID, home.AgentID)
		}
		if err != nil {
			log.Printf("orchhost: waking %s: %v", botID, err)
		}
	}
}
