package botstore

// DismissSuggestion hides bot's suggestion id for good: its id names its evidence.
func (s *Store) DismissSuggestion(bot, id string) error {
	if _, err := s.Bot(bot); err != nil {
		return err
	}
	return s.change(func() error {
		_, err := s.db.Exec(`INSERT OR IGNORE INTO bot_suggestion_dismissals (bot_id, id) VALUES (?, ?)`, bot, id)
		return err
	})
}

// DismissedSuggestions is the ids of bot's suggestions the owner dismissed.
func (s *Store) DismissedSuggestions(bot string) (map[string]bool, error) {
	rows, err := s.db.Query(`SELECT id FROM bot_suggestion_dismissals WHERE bot_id = ?`, bot)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := map[string]bool{}
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			return nil, err
		}
		out[id] = true
	}
	return out, rows.Err()
}
