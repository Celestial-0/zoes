package botstore

import (
	"errors"
	"fmt"
	"slices"
)

// The kinds of mark the owner puts on an item of a bot's chat. A bot never marks.
const (
	MarkReact = "react"
	MarkPin   = "pin"
)

// Reactions are the emoji the owner may react with.
var Reactions = []string{"👍", "❤️", "🎉", "👀", "✅", "🙏"}

// Mark is one of the owner's marks on item ItemID of session AgentID in a bot's chat: a reaction (Value is its emoji)
// or a pin (Value "").
type Mark struct {
	AgentID, ItemID, Kind, Value string
	At                           int64
}

// Marks is every mark on bot id's chat, oldest first.
func (s *Store) Marks(id string) ([]Mark, error) {
	rows, err := s.db.Query(`SELECT agent_id, item_id, kind, value, at FROM bot_marks WHERE bot_id = ? ORDER BY at, rowid`, id)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Mark
	for rows.Next() {
		var m Mark
		if err := rows.Scan(&m.AgentID, &m.ItemID, &m.Kind, &m.Value, &m.At); err != nil {
			return nil, err
		}
		out = append(out, m)
	}
	return out, rows.Err()
}

// SetMark puts m on bot id's chat, or takes it off when on is false. Putting one that is there, or taking off one that
// isn't, changes nothing.
func (s *Store) SetMark(id string, m Mark, on bool) error {
	switch {
	case m.Kind == MarkReact && slices.Contains(Reactions, m.Value), m.Kind == MarkPin && m.Value == "":
	default:
		return fmt.Errorf("%q %q isn't a mark", m.Kind, m.Value)
	}
	if m.AgentID == "" || m.ItemID == "" {
		return errors.New("a mark names a chat item")
	}
	return s.change(func() error {
		if _, err := s.Bot(id); err != nil {
			return err
		}
		if !on {
			_, err := s.db.Exec(`DELETE FROM bot_marks WHERE bot_id = ? AND agent_id = ? AND item_id = ? AND kind = ? AND value = ?`, id, m.AgentID, m.ItemID, m.Kind, m.Value)
			return err
		}
		_, err := s.db.Exec(`INSERT INTO bot_marks (bot_id, agent_id, item_id, kind, value, at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING`,
			id, m.AgentID, m.ItemID, m.Kind, m.Value, m.At)
		return err
	})
}

// Reply is what the owner's message replies to: item ToItemID of session ToAgentID, quoted as Snippet.
type Reply struct {
	ToAgentID, ToItemID, Snippet string
}

// SetReply records that the owner's item itemID of session agentID replies to r.
func (s *Store) SetReply(agentID, itemID string, r Reply) error {
	if agentID == "" || itemID == "" || r.ToAgentID == "" || r.ToItemID == "" {
		return errors.New("a reply names both chat items")
	}
	return s.change(func() error {
		_, err := s.db.Exec(`INSERT INTO bot_replies (agent_id, item_id, to_agent_id, to_item_id, snippet) VALUES (?, ?, ?, ?, ?)
ON CONFLICT (agent_id, item_id) DO UPDATE SET to_agent_id = excluded.to_agent_id, to_item_id = excluded.to_item_id, snippet = excluded.snippet`,
			agentID, itemID, r.ToAgentID, r.ToItemID, r.Snippet)
		return err
	})
}

// Replies is what each of session agentID's items that replies to another replies to, by item id.
func (s *Store) Replies(agentID string) (map[string]Reply, error) {
	rows, err := s.db.Query(`SELECT item_id, to_agent_id, to_item_id, snippet FROM bot_replies WHERE agent_id = ?`, agentID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := map[string]Reply{}
	for rows.Next() {
		var item string
		var r Reply
		if err := rows.Scan(&item, &r.ToAgentID, &r.ToItemID, &r.Snippet); err != nil {
			return nil, err
		}
		out[item] = r
	}
	return out, rows.Err()
}
