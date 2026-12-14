package wsserver

import (
	"errors"
	"log"
	"slices"

	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// botTimeline serves bot.timeline to a conn that offers bots.v2: the newest page of the bot's chat across its Home
// chats, or the page before the item agentId and beforeSeq name.
func (c *conn) botTimeline(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	if _, err := c.s.Bots.Bot(m.BotID); err != nil {
		c.botDone(m.ID, err)
		return nil
	}
	chats, err := c.s.Orch.Store().HomeChats(m.BotID)
	if err != nil {
		return err
	}
	limit := defaultPage
	if m.Limit != nil {
		limit = int(*m.Limit)
	}
	before := int64(0)
	if m.BeforeSeq != nil {
		before = int64(max(0, min(*m.BeforeSeq, 1<<53)))
	}
	subagents := slices.Contains(c.caps, proto.CapSubagents)
	page, older := pageChats(chats, m.AgentID, before, limit, func(id string) []proto.Item { return c.s.chatItems(id, subagents) })
	c.send(proto.NewBotTimeline(m.ID, m.BotID, page, older))
	return nil
}

// botAttachment serves a file the bot's card names.
func (c *conn) botAttachment(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	name, data, err := c.s.Bots.SentFile(m.BotID, m.FileID)
	if err != nil {
		c.botDone(m.ID, err)
		return nil
	}
	c.send(proto.BotAttachment{Type: "bot.attachment", ID: m.ID, BotID: m.BotID, FileID: m.FileID, Name: name, Data: data})
	return nil
}

// botRead moves the owner's read mark of a bot's chat forward to item seq of Home chat agentId; one already past it
// stays, so a client that lags makes nothing unread again. With unread, it moves the mark back instead.
func (c *conn) botRead(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	if m.Unread {
		c.botDone(m.ID, c.s.markUnread(m.BotID))
		return nil
	}
	c.botDone(m.ID, c.s.markRead(m.BotID, m.AgentID, int64(m.Seq)))
	return nil
}

// markUnread moves bot's read mark back to just before the latest thing it said; a mark already before it stays.
func (s *Server) markUnread(bot string) error {
	if _, err := s.Bots.Bot(bot); err != nil {
		return err
	}
	agent, seq, err := s.Orch.Store().LastSaid(bot)
	if err != nil || agent == "" {
		return err
	}
	chats, err := s.Orch.Store().HomeChats(bot)
	if err != nil {
		return err
	}
	at := func(id string) int { return slices.IndexFunc(chats, func(c orch.HomeChat) bool { return c.ID == id }) }
	read, readSeq, err := s.Bots.ReadMark(bot)
	if err != nil {
		return err
	}
	if was := at(read); was < at(agent) || was == at(agent) && readSeq < seq {
		return nil
	}
	return s.Bots.SetReadMark(bot, agent, seq-1)
}

func (s *Server) markRead(bot, agent string, seq int64) error {
	if _, err := s.Bots.Bot(bot); err != nil {
		return err
	}
	chats, err := s.Orch.Store().HomeChats(bot)
	if err != nil {
		return err
	}
	at := func(id string) int { return slices.IndexFunc(chats, func(c orch.HomeChat) bool { return c.ID == id }) }
	if at(agent) < 0 {
		return errors.New("That isn't one of this bot's chats")
	}
	read, readSeq, err := s.Bots.ReadMark(bot)
	if err != nil {
		return err
	}
	if was := at(read); was > at(agent) || was == at(agent) && readSeq >= seq {
		return nil
	}
	return s.Bots.SetReadMark(bot, agent, seq)
}

// unread fills what of bot b's chat its owner hasn't read.
func (s *Server) unread(b *proto.BotInfo) {
	if s.Orch == nil {
		return
	}
	agent, seq, err := s.Bots.ReadMark(b.ID)
	if err == nil {
		b.UnreadAgentID, b.UnreadItemID, err = s.Orch.Store().Unread(b.ID, agent, seq)
	}
	if err != nil {
		log.Printf("bots: unread of %s: %v", b.ID, err)
	}
	b.Unread = b.UnreadItemID != ""
}

// pageChats is the last limit items of chats, oldest first, or of what comes before item beforeSeq of chat at, and
// whether more come before them. A chat with no items has no place in a page; an unknown at gives an empty one.
func pageChats(chats []orch.HomeChat, at string, beforeSeq int64, limit int, items func(id string) []proto.Item) ([]proto.BotChat, bool) {
	end := len(chats)
	if at != "" {
		end = slices.IndexFunc(chats, func(c orch.HomeChat) bool { return c.ID == at }) + 1
	}
	var out []proto.BotChat
	older := false
	for i := end - 1; i >= 0; i-- {
		its := items(chats[i].ID)
		if chats[i].ID == at {
			its = slices.DeleteFunc(its, func(it proto.Item) bool { return it.Seq >= beforeSeq })
		}
		if len(its) == 0 {
			continue
		}
		if limit == 0 {
			older = true
			break
		}
		if len(its) > limit {
			its, older = its[len(its)-limit:], true
		}
		limit -= len(its)
		out = append(out, proto.BotChat{AgentID: chats[i].ID, StartedAt: chats[i].CreatedAt, Items: its})
		if older {
			break
		}
	}
	slices.Reverse(out)
	return out, older
}

// chatItems is a session's whole timeline: live while it runs, the store's once it ended.
func (s *Server) chatItems(id string, subagents bool) []proto.Item {
	if a, err := s.Agents.Get(id); err == nil {
		if subagents {
			items, _ := a.Timeline.PageWithSubagents(0, 1<<30)
			return items
		}
		items, _ := a.Timeline.Page(0, 1<<30)
		return items
	}
	items, _ := s.Orch.Store().Items(id)
	if !subagents {
		items = slices.DeleteFunc(items, func(it proto.Item) bool { return it.ParentToolUseID != "" })
	}
	return items
}
