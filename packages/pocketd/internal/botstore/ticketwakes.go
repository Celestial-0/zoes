package botstore

// TicketsTold is, by ticket id, the change each ticket last woke its bot for.
func (s *Store) TicketsTold() (map[string]string, error) {
	rows, err := s.db.Query(`SELECT ticket_id, told FROM bot_ticket_wakes`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	told := map[string]string{}
	for rows.Next() {
		var id, change string
		if err := rows.Scan(&id, &change); err != nil {
			return nil, err
		}
		told[id] = change
	}
	return told, rows.Err()
}

func (s *Store) SetTicketTold(id, change string) error {
	_, err := s.db.Exec(`INSERT INTO bot_ticket_wakes (ticket_id, told) VALUES (?, ?)
		ON CONFLICT (ticket_id) DO UPDATE SET told = excluded.told`, id, change)
	return err
}
