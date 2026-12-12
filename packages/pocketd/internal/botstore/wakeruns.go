package botstore

// How a wake run ended: the empty outcome is a turn still going.
const (
	OutcomeDone   = "done"
	OutcomeQuiet  = "quiet"
	OutcomeFailed = "failed"
)

// wakeRunsKept is how many wake runs a bot keeps, newest first.
const wakeRunsKept = 200

// WakeRun is a turn pocketd queued in a bot's Home chat because a ticket it filed changed. TurnAfter, TurnPrompt and
// TurnEntry find that turn again after a restart.
type WakeRun struct {
	ID, BotID, TicketID   string
	TicketNumber          int64
	Change                string
	Agent                 string
	StartedAt, EndedAt    int64
	Outcome, Summary      string
	TurnAfter             int64
	TurnPrompt, TurnEntry string
}

const wakeRunCols = `id, bot_id, ticket_id, ticket_number, change, agent_id, started_at, ended_at, outcome, summary, turn_after, turn_prompt, turn_entry`

func scanWakeRun(row scanner) (WakeRun, error) {
	var r WakeRun
	err := row.Scan(&r.ID, &r.BotID, &r.TicketID, &r.TicketNumber, &r.Change, &r.Agent, &r.StartedAt, &r.EndedAt, &r.Outcome, &r.Summary,
		&r.TurnAfter, &r.TurnPrompt, &r.TurnEntry)
	return r, err
}

// BeginWakeRun records a wake run that started. The same id again records nothing, so a wake sent twice under one key
// is one run.
func (s *Store) BeginWakeRun(r WakeRun) (added bool, err error) {
	err = s.change(func() error {
		res, err := s.db.Exec(`INSERT OR IGNORE INTO bot_wake_runs (`+wakeRunCols+`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
			r.ID, r.BotID, r.TicketID, r.TicketNumber, r.Change, r.Agent, r.StartedAt, r.EndedAt, r.Outcome, r.Summary, r.TurnAfter, r.TurnPrompt, r.TurnEntry)
		if err != nil {
			return err
		}
		n, err := res.RowsAffected()
		added = n > 0
		if err != nil || !added {
			return err
		}
		_, err = s.db.Exec(`DELETE FROM bot_wake_runs WHERE bot_id = ? AND id NOT IN
			(SELECT id FROM bot_wake_runs WHERE bot_id = ? ORDER BY started_at DESC, rowid DESC LIMIT ?)`, r.BotID, r.BotID, wakeRunsKept)
		return err
	})
	return added, err
}

// EndWakeRun records how run id ended. A run that already ended stays as it was.
func (s *Store) EndWakeRun(id string, ended int64, outcome, summary string) error {
	return s.change(func() error {
		_, err := s.db.Exec(`UPDATE bot_wake_runs SET ended_at = ?, outcome = ?, summary = ? WHERE id = ? AND ended_at = 0`, ended, outcome, summary, id)
		return err
	})
}

// RebindWakeRun points an open run at the queue entry of another chat, where a Home chat that ended sent its turn.
// The entry is that chat's, so the turn is looked for there from its start.
func (s *Store) RebindWakeRun(id, agent, entry string) error {
	return s.change(func() error {
		_, err := s.db.Exec(`UPDATE bot_wake_runs SET agent_id = ?, turn_entry = ?, turn_after = 0 WHERE id = ? AND ended_at = 0`, agent, entry, id)
		return err
	})
}

// WakeRuns is bot id's wake runs, newest first.
func (s *Store) WakeRuns(id string) ([]WakeRun, error) {
	return s.wakeRuns(`bot_id = ?`, id)
}

// OpenWakeRuns is every wake run whose turn has not ended.
func (s *Store) OpenWakeRuns() ([]WakeRun, error) {
	return s.wakeRuns(`ended_at = 0`)
}

func (s *Store) wakeRuns(where string, args ...any) ([]WakeRun, error) {
	rows, err := s.db.Query(`SELECT `+wakeRunCols+` FROM bot_wake_runs WHERE `+where+` ORDER BY started_at DESC, rowid DESC`, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []WakeRun
	for rows.Next() {
		r, err := scanWakeRun(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}
