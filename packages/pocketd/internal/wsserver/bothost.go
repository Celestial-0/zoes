package wsserver

import (
	"errors"
	"slices"
	"strings"

	"pocketd/internal/botstore"
	"pocketd/internal/launch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/timeline"
)

// botHostVerb serves bot.host.open and bot.host.pull to the owner's pocketd on another computer, which runs one of its
// bots on this host: this host keeps a copy of the bot only to run it, and gives its folder and facts back.
func (c *conn) botHostVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Launch == nil || c.s.Lent == nil || !slices.Contains(c.caps, proto.CapBotsHost) {
		return proto.ErrMalformed
	}
	switch m.Type {
	case "bot.host.open":
		w, key := launchWho(c.who), "bot:"+m.Shipment.Bot.ID+":"+c.key+":"+m.ID
		go func() {
			agent, err := c.s.openShipped(w, key, *m.Shipment, m.From, m.GroupID, m.Secrets)
			if err != nil {
				c.botDone(m.ID, err)
				return
			}
			c.send(proto.BotHostOpened{Type: "bot.host.opened", ID: m.ID, AgentID: agent})
		}()
	case "bot.host.pull":
		go func() {
			// The owner's computer pulls as the bot's turn ends: its first run is over once that turn is judged.
			c.s.Launch.Judged(m.BotID)
			b, err := c.s.Bots.Bot(m.BotID)
			if err == nil && b.Host == "" {
				err = botstore.ErrUnknown
			}
			var sh botstore.Shipment
			if err == nil {
				sh, err = c.s.Bots.Ship(m.BotID)
			}
			if err != nil {
				c.botDone(m.ID, err)
				return
			}
			c.send(proto.BotHostShipment{Type: "bot.host.shipment", ID: m.ID, Shipment: sh})
		}()
	}
	return nil
}

var errLentSecret = errors.New("a shipped bot lends only its own connectors' secrets")

// openShipped keeps sh as the copy of computer from's bot this host runs, in the project here named as the bot's is
// there, lends its connectors their secrets, and opens its Home chat (a live one stays).
func (s *Server) openShipped(w launch.Who, key string, sh botstore.Shipment, from, group string, secrets map[string]string) (string, error) {
	id := sh.Bot.ID
	prefix := lentPrefix(id)
	for item := range secrets {
		if !strings.HasPrefix(item, prefix) {
			return "", errLentSecret
		}
	}
	var f registry.File
	if s.Registry != nil {
		f = s.Registry.Load()
	}
	was, err := s.Bots.Bot(id)
	switched := err == nil && was.Harness() != sh.Bot.Harness() && s.Launch.LiveHome(was)
	if err := s.Bots.Receive(sh, from, projectNamed(f, sh.Project)); err != nil {
		return "", err
	}
	s.Lent.Lend(prefix, secrets)
	home, err := s.Launch.Home(id, group, func(spec proto.LaunchSpec) launch.Result { return s.run(w, key, spec) })
	if err != nil {
		s.Lent.Lend(prefix, nil)
		return "", err
	}
	// The owner's computer can't write in a chat of this host, so a switch is noted here.
	if switched && s.Agents != nil {
		if a, err := s.Agents.Get(home.AgentID); err == nil {
			a.Record(timeline.SwitchNotice(was.Harness(), sh.Bot.Harness()))
		}
	}
	return home.AgentID, nil
}

func lentPrefix(bot string) string { return "connector/" + bot + "/" }

// DropLent forgets the secrets lent to a bot of another computer once session, its Home chat here, has closed. The
// close of a chat a newer Home already replaced, or of a worker, keeps them.
func (s *Server) DropLent(session string) {
	if s.Bots == nil || s.Lent == nil {
		return
	}
	run, err := s.Bots.RunOfAgent(session)
	if err != nil {
		return
	}
	if b, err := s.Bots.Bot(run.BotID); err == nil && b.Host != "" && b.Terminal == run.Terminal {
		s.Lent.Lend(lentPrefix(b.ID), nil)
	}
}

// projectNamed is the id of the project f lists under name, "" when it lists none.
func projectNamed(f registry.File, name string) string {
	for _, p := range f.Projects {
		if name != "" && f.Name(p) == name {
			return f.Repos[p].ID
		}
	}
	return ""
}
