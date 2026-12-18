package wsserver

import (
	"context"
	"log"
	"slices"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

// botsFeed sends bot.list and group.list to an owner connection that offers bots.v2, on hello and after each change
// the bot store commits.
func (c *conn) botsFeed(caps []string) {
	if c.s.Bots == nil || !c.who.Has(peer.Own) || !slices.Contains(caps, proto.CapBotsV2) {
		return
	}
	if c.stopBots != nil {
		c.pushBotsAgain()
		return
	}
	// One slot: changes that land while a push runs fold into one more push, and the store's writer never waits.
	changed := make(chan struct{}, 1)
	nudge := func() {
		select {
		case changed <- struct{}{}:
		default:
		}
	}
	unsubscribe := c.s.Bots.Subscribe(nudge)
	ctx, cancel := context.WithCancel(c.ctx)
	c.pushBotsAgain = nudge
	c.s.botFeeds.Store(c, nil)
	c.stopBots = func() {
		unsubscribe()
		c.s.botFeeds.Delete(c)
		cancel()
	}
	go func() {
		for {
			c.pushBots()
			select {
			case <-ctx.Done():
				return
			case <-changed:
			}
			c.pushChangedMarks()
		}
	}()
}

// pushBots sends both lists whole, then each bot's skills, and the memory of each bot the conn asked for. A list read that fails sends neither; the next change tries again.
func (c *conn) pushBots() {
	bs, err := c.s.Bots.Bots()
	if err != nil {
		log.Printf("bots: listing bots: %v", err)
		return
	}
	gs, err := c.s.Bots.Groups()
	if err != nil {
		log.Printf("bots: listing groups: %v", err)
		return
	}
	members := make(map[string][]string, len(gs))
	for _, g := range gs {
		ms, err := c.s.Bots.Members(g.ID)
		if err != nil {
			log.Printf("bots: listing the members of %s: %v", g.ID, err)
			return
		}
		for _, m := range ms {
			members[g.ID] = append(members[g.ID], m.ID)
		}
	}
	connectors, err := c.s.Bots.ConnectorNames()
	if err != nil {
		log.Printf("bots: listing connectors: %v", err)
		return
	}
	var f registry.File
	if c.s.Registry != nil {
		f = c.s.Registry.Load()
	}
	paths := projectPaths(f)
	infos := botInfos(bs, paths, connectors)
	sessions, asks := c.s.botWork()
	for i := range infos {
		infos[i].Job = c.s.Bots.BotJob(bs[i].ID)
		c.s.unread(&infos[i])
		own, open := sessions, asks
		if bs[i].RunsOn != "" {
			own, open = nil, nil
			if c.s.BotWork != nil {
				own, open = c.s.BotWork(bs[i].RunsOn, bs[i].ID)
			}
		}
		infos[i].Running, infos[i].Needs = atWork(bs[i].ID, own, open)
		if c.s.HostError != nil && bs[i].RunsOn != "" {
			infos[i].HostError = c.s.HostError(bs[i])
		}
	}
	c.send(proto.NewBotList(infos))
	c.send(proto.NewGroupList(groupInfos(gs, members, paths)))
	for _, b := range bs {
		c.pushSkills(b.ID)
	}
	c.pushTemplates("")
	c.pushDrafts()
	c.pushMemories()
}

// projectPaths maps each listed project's id to its path.
func projectPaths(f registry.File) map[string]string {
	paths := make(map[string]string, len(f.Projects))
	for _, p := range f.Projects {
		if id := f.Repos[p].ID; id != "" {
			paths[id] = p
		}
	}
	return paths
}

// botInfos is bs as clients see them, each with its connectors' names; a project id no longer listed goes out as no
// project.
func botInfos(bs []botstore.Bot, paths map[string]string, connectors map[string][]string) []proto.BotInfo {
	out := make([]proto.BotInfo, 0, len(bs))
	for _, b := range bs {
		terminal, home := b.Terminal, ""
		if b.RunsOn != "" {
			terminal, home = "", b.RemoteHome
		}
		out = append(out, proto.BotInfo{
			ID: b.ID, Name: b.Name, Project: paths[b.Project], Template: b.Template, Model: b.Model, Effort: b.Effort,
			Agent: b.Harness(), Workers: b.WorkerHarnesses(), Access: b.Access, GitHubIdentity: b.GitHubIdentity, Paused: b.Paused, TerminalID: terminal,
			Avatar: b.Avatar, FirstRun: b.FirstRun, Kickoff: b.Kickoff, KickoffError: b.KickoffError, CreatedAt: b.CreatedAt, Connectors: connectors[b.ID],
			CodeWork: b.CodeWork, OpenAtOnce: b.OpenAtOnce, TicketQuiet: b.QuietTicketChanges, TicketOnlyFound: b.TicketOnlyFound, Tickets: b.Tickets,
			BotWakes: botWakes(b.BotWakes), Host: b.RunsOn, HomeAgentID: home,
			Projects: projectsAt(b.Projects, paths), Pinned: b.PinnedAt != 0, PinnedAt: b.PinnedAt, NewWork: b.NewWork, Folders: b.KeepTo, Allow: b.Allow, Reviews: b.Reviews,
		})
	}
	return out
}

// projectsAt is the paths of ids, in order, leaving out those no longer listed.
func projectsAt(ids []string, paths map[string]string) []string {
	var out []string
	for _, id := range ids {
		if p := paths[id]; p != "" {
			out = append(out, p)
		}
	}
	return out
}

// groupInfos is gs as clients see them, each with its members' bot ids in order.
func groupInfos(gs []botstore.Group, members map[string][]string, paths map[string]string) []proto.GroupInfo {
	out := make([]proto.GroupInfo, 0, len(gs))
	for _, g := range gs {
		out = append(out, proto.GroupInfo{
			ID: g.ID, Name: g.Name, Project: paths[g.Project], Template: g.Template,
			GitHubIdentity: g.GitHubIdentity, Members: members[g.ID], CreatedAt: g.CreatedAt,
		})
	}
	return out
}

func botWakes(l []botstore.BotWake) []proto.BotWake {
	out := make([]proto.BotWake, len(l))
	for i, w := range l {
		out[i] = proto.BotWake(w)
	}
	return out
}

func storeBotWakes(l *[]proto.BotWake) *[]botstore.BotWake {
	if l == nil {
		return nil
	}
	out := make([]botstore.BotWake, len(*l))
	for i, w := range *l {
		out[i] = botstore.BotWake(w)
	}
	return &out
}
