package botstore

import (
	"database/sql"
	"errors"
)

// Handoff is the bot an owner handed a ticket to, and when (unix ms).
type Handoff struct {
	BotID string
	At    int64
}

// HandTicket records that the owner handed ticket id to botID, replacing an earlier handoff to another bot.
func (s *Store) HandTicket(id, botID string, at int64) error {
	_, err := s.db.Exec(`INSERT INTO ticket_handoffs (ticket_id, bot_id, at) VALUES (?, ?, ?)
		ON CONFLICT (ticket_id) DO UPDATE SET bot_id = excluded.bot_id, at = excluded.at`, id, botID, at)
	return err
}

// TicketHandoff is the handoff of ticket id, and false when it was handed to no bot.
func (s *Store) TicketHandoff(id string) (Handoff, bool, error) {
	var h Handoff
	err := s.db.QueryRow(`SELECT bot_id, at FROM ticket_handoffs WHERE ticket_id = ?`, id).Scan(&h.BotID, &h.At)
	if errors.Is(err, sql.ErrNoRows) {
		return Handoff{}, false, nil
	}
	return h, err == nil, err
}
