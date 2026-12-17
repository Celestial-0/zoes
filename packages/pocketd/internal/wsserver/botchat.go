package wsserver

import (
	"bytes"
	"cmp"
	"errors"
	"image"
	_ "image/gif"
	_ "image/jpeg"
	_ "image/png"
	"maps"
	"slices"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

var (
	errNotItsChat = errors.New("That isn't one of this bot's chats")
	errNoItem     = errors.New("That message is no longer there")
)

// botItem is item id of bot's Home chat session.
func (s *Server) botItem(bot, session, id string) (proto.Item, error) {
	if _, err := s.Bots.Bot(bot); err != nil {
		return proto.Item{}, err
	}
	if s.Orch.Store().HomeBot(session) != bot {
		return proto.Item{}, errNotItsChat
	}
	items := s.chatItems(session, false)
	i := slices.IndexFunc(items, func(it proto.Item) bool { return it.ID == id })
	if i < 0 {
		return proto.Item{}, errNoItem
	}
	return items[i], nil
}

// botMark serves bot.react and bot.pin.
func (c *conn) botMark(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	c.botDone(m.ID, c.s.mark(m))
	return nil
}

func (s *Server) mark(m proto.ClientMessage) error {
	s.marking.Lock()
	defer s.marking.Unlock()
	mark := botstore.Mark{AgentID: m.AgentID, ItemID: m.ItemID, Kind: botstore.MarkPin, At: time.Now().UnixMilli()}
	if m.Type == "bot.react" {
		mark.Kind, mark.Value = botstore.MarkReact, m.Emoji
	}
	it, err := s.botItem(m.BotID, m.AgentID, m.ItemID)
	if errors.Is(err, errNoItem) {
		// A rewind or /clear drops items, and leaves their marks to be taken off.
		on, markErr := s.Bots.Marked(m.BotID, mark)
		if markErr != nil || !on || m.Pinned {
			return cmp.Or(markErr, err)
		}
		it.ID, err = m.ItemID, nil
	}
	if err != nil {
		return err
	}
	if m.Type == "bot.react" {
		err = s.Bots.ToggleReaction(m.BotID, mark)
	} else {
		err = s.pin(m, mark, it)
	}
	if err != nil {
		return err
	}
	s.botFeeds.Range(func(k, _ any) bool {
		c := k.(*conn)
		c.markedMu.Lock()
		if c.marked == nil {
			c.marked = map[string]bool{}
		}
		c.marked[m.BotID] = true
		c.markedMu.Unlock()
		return true
	})
	// The mark's own change may have woken the feeds before marked was set.
	s.Bots.Touch()
	return nil
}

// pin keeps the Library and the mark agreeing when the mark can't be written: they are in different databases.
func (s *Server) pin(m proto.ClientMessage, mark botstore.Mark, it proto.Item) error {
	was, err := s.Bots.Marked(m.BotID, mark)
	if err != nil {
		return err
	}
	if err := s.Orch.Store().PinItem(m.AgentID, it, m.Pinned); err != nil {
		return err
	}
	if err := s.Bots.SetMark(m.BotID, mark, m.Pinned); err != nil {
		return errors.Join(err, s.Orch.Store().PinItem(m.AgentID, it, was))
	}
	return nil
}

func (c *conn) pushChangedMarks() {
	c.markedMu.Lock()
	ids := slices.Collect(maps.Keys(c.marked))
	c.marked = nil
	c.markedMu.Unlock()
	for _, id := range ids {
		c.pushMarks(id)
	}
}

const libraryPage = 50

func (c *conn) botLibrary(m proto.ClientMessage) error {
	if c.s.Bots == nil || c.s.Orch == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	if _, err := c.s.Bots.Bot(m.BotID); err != nil {
		c.botDone(m.ID, err)
		return nil
	}
	entries, more, err := c.s.Orch.Store().Library(orch.LibraryQuery{Bot: m.BotID, Filter: m.Filter, Query: m.Query, Oldest: m.Order == "oldest", After: m.After, Limit: libraryPage})
	if err != nil {
		c.botDone(m.ID, err)
		return nil
	}
	c.send(proto.NewBotLibrary(m.ID, m.BotID, entries, more))
	return nil
}

// botFile is a file for a bot, arriving in chunks.
type botFile struct {
	bot, name string
	next      int
	data      []byte
}

// botAttachmentPut takes a file for a bot in chunks, in order, on the read loop: from the owner's clients, and from the
// owner's pocketd on another computer for a bot of its that runs here.
func (c *conn) botAttachmentPut(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) && !slices.Contains(c.caps, proto.CapBotsHost) {
		return proto.ErrMalformed
	}
	err := c.putBotChunk(m)
	if err != nil || !m.Last {
		c.botDone(m.ID, err)
		return nil
	}
	c.send(proto.NewBotAttachmentDone(m.ID, m.BotID, m.FileID))
	return nil
}

func (c *conn) putBotChunk(m proto.ClientMessage) error {
	if _, err := c.s.Bots.Bot(m.BotID); err != nil {
		return err
	}
	if m.Index == 0 {
		delete(c.botFiles, m.FileID)
		if len(c.botFiles) >= fsUploads {
			return errors.New("Too many files uploading at once")
		}
		if c.botFiles == nil {
			c.botFiles = map[string]*botFile{}
		}
		c.botFiles[m.FileID] = &botFile{bot: m.BotID, name: m.Name}
	}
	f := c.botFiles[m.FileID]
	switch {
	case f == nil || f.bot != m.BotID:
		return errors.New("That upload hasn't started")
	case m.Index != f.next:
		delete(c.botFiles, m.FileID)
		return errors.New("A part of that file went missing; send it again")
	case len(f.data)+len(m.Data) > botstore.MaxOwnerFile:
		delete(c.botFiles, m.FileID)
		return errors.New("Files over 20 MB can't be attached")
	}
	f.data, f.next = append(f.data, m.Data...), f.next+1
	if !m.Last {
		return nil
	}
	delete(c.botFiles, m.FileID)
	return c.s.Bots.PutFile(f.bot, m.FileID, f.name, f.data)
}

// promptNote is what m, an agent.prompt to a bot's Home chat, replies to and sends with its text.
func (s *Server) promptNote(m proto.ClientMessage) (orch.Note, error) {
	bot := ""
	if s.Bots != nil && s.Orch != nil {
		bot = s.Orch.Store().HomeBot(m.AgentID)
		if bot == "" {
			if run, err := s.Bots.RunOfAgent(m.AgentID); err == nil && run.Kind == botstore.KindWorker {
				bot = run.BotID
			}
		}
	}
	if bot == "" {
		return orch.Note{}, errors.New("Only a bot's chat takes replies and files")
	}
	b, err := s.Bots.Bot(bot)
	if err != nil {
		return orch.Note{}, err
	}
	var n orch.Note
	switch r := m.ReplyTo; {
	case r == nil:
	case s.Orch.Store().HomeBot(m.AgentID) == "":
		if r.AgentID != m.AgentID {
			return orch.Note{}, errNotItsChat
		}
		items := s.chatItems(r.AgentID, false)
		i := slices.IndexFunc(items, func(it proto.Item) bool { return it.ID == r.ItemID })
		if i < 0 {
			return orch.Note{}, errNoItem
		}
		n.ReplyTo = &proto.ReplyTo{AgentID: r.AgentID, ItemID: r.ItemID, Snippet: orch.Snippet(items[i])}
	case b.Host != "":
		// From the computer that keeps the bot, which has the chat it names and quoted it already.
		n.ReplyTo = r
	default:
		it, err := s.botItem(bot, r.AgentID, r.ItemID)
		if err != nil {
			return orch.Note{}, err
		}
		n.ReplyTo = &proto.ReplyTo{AgentID: r.AgentID, ItemID: r.ItemID, Snippet: orch.Snippet(it)}
	}
	for _, id := range m.FileIDs {
		f, err := s.itemFile(bot, id)
		if err != nil {
			return orch.Note{}, err
		}
		n.Files = append(n.Files, f)
	}
	return n, nil
}

func (s *Server) itemFile(bot, id string) (proto.ItemFile, error) {
	name, data, err := s.Bots.SentFile(bot, id)
	if err != nil {
		return proto.ItemFile{}, err
	}
	f := proto.ItemFile{FileID: id, Name: name, Kind: orch.FileKind(name)}
	if f.Kind == proto.FileImage {
		if size, _, err := image.DecodeConfig(bytes.NewReader(data)); err == nil {
			f.Width, f.Height = size.Width, size.Height
		}
	}
	return f, nil
}
