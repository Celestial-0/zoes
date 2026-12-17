package botstore

import (
	"database/sql"
	"errors"
)

// ReadMark is the last item of bot's chat its owner read: seq of session agent; "" and 0 for none.
func (s *Store) ReadMark(bot string) (agent string, seq int64, err error) {
	err = s.db.QueryRow(`SELECT agent, seq FROM bot_reads WHERE bot_id = ?`, bot).Scan(&agent, &seq)
	if errors.Is(err, sql.ErrNoRows) {
		return "", 0, nil
	}
	return agent, seq, err
}

func (s *Store) SetReadMark(bot, agent string, seq int64) error {
	return s.change(func() error {
		_, err := s.db.Exec(`INSERT INTO bot_reads (bot_id, agent, seq) VALUES (?, ?, ?) ON CONFLICT (bot_id) DO UPDATE SET agent = excluded.agent, seq = excluded.seq`, bot, agent, seq)
		return err
	})
}

// Touch tells subscribers the bot list changed for a reason kept outside the store, as a reply that is now unread.
func (s *Store) Touch() { s.notify() }
