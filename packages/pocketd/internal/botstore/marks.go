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

// Marked says whether bot id's chat has m.
func (s *Store) Marked(id string, m Mark) (bool, error) {
	marks, err := s.Marks(id)
	return slices.ContainsFunc(marks, func(x Mark) bool {
		x.At = m.At
		return x == m
	}), err
}

// ToggleReaction puts the owner's reaction m on bot id's chat, or takes it off when it is there.
func (s *Store) ToggleReaction(id string, m Mark) error {
	on, err := s.Marked(id, m)
	if err != nil {
		return err
	}
	return s.SetMark(id, m, !on)
}
