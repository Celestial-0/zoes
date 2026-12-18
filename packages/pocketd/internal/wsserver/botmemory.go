package wsserver

import (
	"errors"
	"log"
	"slices"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// memoryVerb serves bot.memory, bot.memory.set, bot.memory.suggest and bot.memory.undo to a conn that offers bots.v2. bot.memory answers
// with the bot's memory and has the bots feed send it again after each change; a change answers with an ack.
func (c *conn) memoryVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	now := time.Now().UnixMilli()
	switch m.Type {
	case "bot.memory":
		// Listed before the read, so a change committed in between is pushed rather than missed.
		c.memoryMu.Lock()
		if c.memoryBots == nil {
			c.memoryBots = map[string]bool{}
		}
		c.memoryBots[m.BotID] = true
		c.memoryMu.Unlock()
		if !c.pushMemory(m.ID, m.BotID) {
			c.memoryMu.Lock()
			delete(c.memoryBots, m.BotID)
			c.memoryMu.Unlock()
		}
	case "bot.memory.set":
		if m.Notes != nil {
			c.memoryDone(m.ID, c.s.Bots.EditNotes(m.BotID, m.PreviousNotes, m.Notes, now))
			break
		}
		c.memoryDone(m.ID, c.s.Bots.SetFact(m.BotID, m.FactID, botstore.FactSet{State: m.FactState, Text: m.Text, Project: m.FactProject, Forget: m.Forget}, now))
	case "bot.memory.suggest":
		if timeline.HasCredential(m.Text) || timeline.HasCredential(m.Quote) {
			c.botDone(m.ID, errCredential)
			break
		}
		_, _, err := c.s.Bots.SuggestMemory(m.BotID, botstore.MemoryDraft{Text: m.Text, Quote: m.Quote, Project: m.Project}, now)
		c.memoryDone(m.ID, err)
	case "bot.memory.undo":
		c.memoryDone(m.ID, c.s.Bots.UndoMemory(m.BotID, m.EntryID, now))
	default:
		return proto.ErrMalformed
	}
	return nil
}

// memoryDone answers a memory change: an ack, or the error coded.
func (c *conn) memoryDone(id string, err error) {
	switch {
	case errors.Is(err, botstore.ErrUnknownFact):
		c.send(proto.NewErrorCode(id, proto.CodeUnknownFact, err.Error()))
	case errors.Is(err, botstore.ErrUnknownEntry):
		c.send(proto.NewErrorCode(id, proto.CodeUnknownMemoryEntry, err.Error()))
	case errors.Is(err, botstore.ErrNotLatest):
		c.send(proto.NewErrorCode(id, proto.CodeNotUndoable, err.Error()))
	default:
		c.botDone(id, err)
	}
}

// pushMemory sends bot's memory, as the answer to bot.memory id or, with id "", the push after a change, and says
// whether it could. A bot that is gone is answered unknown_bot, and pushed no more.
func (c *conn) pushMemory(id, bot string) bool {
	// Read and sent under one lock, so a snapshot read before a change never lands after the one read after it.
	c.memorySend.Lock()
	defer c.memorySend.Unlock()
	facts, history, err := c.s.Bots.Memory(bot)
	if err != nil {
		if id != "" {
			c.botDone(id, err)
		} else if !errors.Is(err, botstore.ErrUnknown) {
			log.Printf("bots: reading the memory of %s: %v", bot, err)
			return true
		}
		return false
	}
	c.send(proto.NewBotMemory(id, bot, memoryFacts(facts), memoryEntries(history)))
	return true
}

// pushMemories sends again the memory of each bot this conn asked for, forgetting the bots that are gone.
func (c *conn) pushMemories() {
	c.memoryMu.Lock()
	bots := make([]string, 0, len(c.memoryBots))
	for id := range c.memoryBots {
		bots = append(bots, id)
	}
	c.memoryMu.Unlock()
	for _, id := range bots {
		if !c.pushMemory("", id) {
			c.memoryMu.Lock()
			delete(c.memoryBots, id)
			c.memoryMu.Unlock()
		}
	}
}

func memoryFacts(fs []botstore.Fact) []proto.MemoryFact {
	out := make([]proto.MemoryFact, 0, len(fs))
	for _, f := range fs {
		out = append(out, proto.MemoryFact{ID: f.ID, Text: f.Text, State: f.State,
			Source: proto.MemorySource{Kind: f.SourceKind, Label: f.SourceLabel}, CreatedAt: f.CreatedAt, ChangedAt: f.ChangedAt, Project: f.Project})
	}
	return out
}

func memoryEntries(es []botstore.MemoryEntry) []proto.MemoryEntry {
	out := make([]proto.MemoryEntry, 0, len(es))
	for _, e := range es {
		entry := proto.MemoryEntry{ID: e.ID, FactID: e.FactID, Change: e.Change, Actor: e.Actor, Text: e.Text, At: e.At, Undoable: e.Undoable, Archived: e.Archived}
		for _, m := range e.Merged {
			entry.Merged = append(entry.Merged, proto.MemoryMerge{From: m.From, Into: m.Into})
		}
		out = append(out, entry)
	}
	return out
}
