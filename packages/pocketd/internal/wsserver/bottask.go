package wsserver

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"slices"

	"pocketd/internal/bots"
	"pocketd/internal/broker"
	"pocketd/internal/hosts"
	"pocketd/internal/orch"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func (s *Server) createThread(m proto.ClientMessage) error {
	b, err := s.Bots.Bot(m.BotID)
	if err != nil {
		return err
	}
	if b.Paused || s.Orch == nil || s.homeOf(b) != m.AgentID || s.Orch.Store().HomeBot(m.AgentID) != b.ID {
		return errors.New("Open the bot's active home chat to create a thread")
	}
	if m.Project != "" && (s.Registry == nil || !slices.Contains(s.Registry.Load().Projects, m.Project)) {
		return errors.New("Choose a project on this computer")
	}
	id := "thread-" + m.TaskID
	_, err = s.Orch.Dispatch(orch.NewCommand(id, orch.CmdDelegate, m.AgentID, orch.DelegatePayload{
		TaskID: id, OwnerThread: true, Agent: b.WorkerHarnesses()[0], Project: m.Project, Title: m.Title, Brief: m.Text,
	}))
	return err
}

// botTask serves bot.worker.stop and bot.proof: to the owner's clients, and to the owner's pocketd on another computer
// for a bot of its that runs here.
func (c *conn) botTask(m proto.ClientMessage) error {
	if c.s.StopTask == nil || c.s.Proof == nil || (!slices.Contains(c.caps, proto.CapBotsHost) && !slices.Contains(c.caps, proto.CapBotsV2)) {
		return proto.ErrMalformed
	}
	go func() {
		if m.Type == "bot.worker.stop" {
			c.botDone(m.ID, c.s.StopTask(context.WithoutCancel(c.ctx), m.BotID, m.TaskID))
			return
		}
		p, err := c.s.Proof(c.ctx, m.BotID, m.TaskID)
		if err != nil {
			c.botDone(m.ID, err)
			return
		}
		c.send(proto.NewBotProof(m.ID, m.BotID, m.TaskID, p))
	}()
	return nil
}

// openAsk is an open ask as its answer needs it: the session to answer, and what "always" saves for the bot asking.
type openAsk struct {
	session   string
	bot, rule string
}

// ask finds open request id, here or, tagged, on a linked host.
func (c *conn) ask(id string) (openAsk, bool) {
	for _, req := range c.s.Broker.Open() {
		if req.RequestID != id {
			continue
		}
		a := openAsk{session: req.AgentID}
		if c.s.Bots == nil {
			return a, true
		}
		if run, err := c.s.Bots.RunOfAgent(broker.Asker(req)); err == nil {
			a.bot = run.BotID
			a.rule, _ = bots.AllowRule(req.Detail.Command)
		}
		return a, true
	}
	if !hosts.Tagged(id) || c.s.AskingBot == nil {
		return openAsk{}, false
	}
	r, err := c.s.Orch.Store().OpenRequest(id)
	if err != nil {
		return openAsk{}, false
	}
	var p orch.Permission
	json.Unmarshal(r.Payload, &p)
	return openAsk{r.Session, c.s.AskingBot(id), p.Rule}, true
}

var (
	errOwnerSaves = errors.New("Only the owner lets a bot run a command without asking")
	errSavedThere = errors.New("This bot's settings are on its owner's computer; choose Always there, or allow it once")
)

// maySave says whether this client's "always" can be kept for the bot asking a. This host's copy of another computer's
// bot is replaced by the next one sent, so there only that computer saves.
func (c *conn) maySave(a openAsk) error {
	if !c.who.Has(peer.Own) {
		return errOwnerSaves
	}
	if a.bot == "" || c.clientID == "pocketd-host-link" {
		return nil
	}
	if b, err := c.s.Bots.Bot(a.bot); err == nil && b.Host != "" {
		return errSavedThere
	}
	return nil
}

// saveAlways has the bot that asked a run its command without asking from now on, and tells the client.
func (c *conn) saveAlways(a openAsk) error {
	if a.bot == "" || a.rule == "" {
		return nil
	}
	if err := c.s.Bots.AllowCommand(a.bot, a.rule); err != nil {
		log.Printf("bots: letting %s run a command: %v", a.bot, err)
		return errors.New("Allowed once; it couldn't be saved to the bot's settings")
	}
	if b, err := c.s.Bots.Bot(a.bot); err == nil {
		c.send(proto.NewBotNotice(b.ID, "Saved to "+b.Name+"'s settings"))
	}
	return nil
}

// closeGoal serves bot.goal.close: the owner ends a goal of their bot here, whether or not its criteria hold.
func (c *conn) closeGoal(m proto.ClientMessage) error {
	if c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	g, err := c.s.Orch.Store().Goal(m.GoalID)
	switch {
	case err != nil:
	case g == nil || g.Owner != m.BotID:
		err = &orch.Failure{Code: orch.CodeNotFound, Message: "This bot has no such goal"}
	default:
		_, err = c.s.Orch.Dispatch(orch.NewCommand("", orch.CmdGoalUpdate, g.Session, orch.GoalPayload{GoalID: g.ID, State: orch.GoalClosed, Owner: true}))
	}
	c.botDone(m.ID, err)
	return nil
}
