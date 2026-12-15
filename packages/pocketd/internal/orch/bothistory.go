package orch

import (
	"slices"

	"pocketd/internal/proto"
)

// HomeChat is one of a bot's Home chats, as the store keeps it.
type HomeChat struct {
	ID        string
	CreatedAt int64
}

// MarkHome keeps session as one of bot's Home chats, past retention.
func (s *Store) MarkHome(session, bot string, now int64) error {
	return s.Tx(func(tx *Tx) error {
		if _, err := tx.Exec(`INSERT INTO sessions (id, bot_id, created_at) VALUES (?, ?, ?) ON CONFLICT (id) DO UPDATE SET bot_id = excluded.bot_id`, session, bot, now); err != nil {
			return err
		}
		return fillLibrary(tx, session)
	})
}

// AdoptHome is MarkHome for a session the store already keeps; one it dropped stays dropped.
func (s *Store) AdoptHome(session, bot string) error {
	_, err := s.db.Exec(`UPDATE sessions SET bot_id = ? WHERE id = ?`, bot, session)
	return err
}

// ForgetBot hands a deleted bot's Home chats back to retention.
func (s *Store) ForgetBot(bot string) error {
	_, err := s.db.Exec(`UPDATE sessions SET bot_id = '' WHERE bot_id = ?`, bot)
	return err
}

// IsHome says whether session is a bot's Home chat.
func (s *Store) IsHome(session string) bool {
	return s.HomeOf(session) != ""
}

// HomeOf is the bot session is a Home chat of; "" when it is none.
func (s *Store) HomeOf(session string) string {
	var bot string
	s.db.QueryRow(`SELECT bot_id FROM sessions WHERE id = ?`, session).Scan(&bot)
	return bot
}

// Unread is the divider of what a bot's chat holds past item seq of Home chat agent ("" for none read): the first item
// there that its owner didn't write, "" when nothing the bot said is among them.
func (s *Store) Unread(bot, agent string, seq int64) (session, item string, err error) {
	chats, err := s.HomeChats(bot)
	if err != nil {
		return "", "", err
	}
	from := max(0, slices.IndexFunc(chats, func(c HomeChat) bool { return c.ID == agent }))
	for _, c := range chats[from:] {
		after := int64(0)
		if c.ID == agent {
			after = seq
		}
		items, err := s.itemsAfter(c.ID, after)
		if err != nil {
			return "", "", err
		}
		for _, it := range items {
			first, says := unreadAs(it)
			if first && item == "" {
				session, item = c.ID, it.ID
			}
			if says {
				return session, item, nil
			}
		}
	}
	return "", "", nil
}

// LastSaid is the latest item of bot's chat that makes it unread, and the Home chat it is in; "" when the bot has said
// nothing yet.
func (s *Store) LastSaid(bot string) (session string, seq int64, err error) {
	chats, err := s.HomeChats(bot)
	if err != nil {
		return "", 0, err
	}
	for _, c := range slices.Backward(chats) {
		items, err := s.itemsAfter(c.ID, 0)
		if err != nil {
			return "", 0, err
		}
		for _, it := range slices.Backward(items) {
			if _, says := unreadAs(it); says {
				return c.ID, it.Seq, nil
			}
		}
	}
	return "", 0, nil
}

// unreadAs says whether the divider may sit above it, and whether it alone makes the chat unread.
func unreadAs(it proto.Item) (divides, says bool) {
	switch it.Kind {
	case "assistant", "plan", "delivery", "host_link", "connector_request", "file", "report":
		return true, true
	case "result":
		return it.Error != "", it.Error != ""
	case "user":
		return it.Origin != "", false
	case "ask":
		return it.Ask != nil && it.Ask.Answer == "", it.Ask != nil && it.Ask.Answer == ""
	case "thinking", "compact", "handoff":
		return false, false
	}
	return true, false
}

func (s *Store) itemsAfter(session string, seq int64) ([]proto.Item, error) {
	return s.queryItems(`SELECT body FROM items WHERE session_id = ? AND seq > ? AND parent_tool = '' ORDER BY seq`, session, seq)
}

// HomeChats is bot's Home chats, oldest first.
func (s *Store) HomeChats(bot string) ([]HomeChat, error) {
	rows, err := s.db.Query(`SELECT id, created_at FROM sessions WHERE bot_id = ? ORDER BY created_at, rowid`, bot)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []HomeChat
	for rows.Next() {
		var c HomeChat
		if err := rows.Scan(&c.ID, &c.CreatedAt); err != nil {
			return nil, err
		}
		out = append(out, c)
	}
	return out, rows.Err()
}
