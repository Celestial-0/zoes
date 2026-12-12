package botstore

// Where a bot's kickoff, the hidden first turn of its Home chat, stands.
const (
	KickoffStarting    = "starting"     // its Home chat is starting
	KickoffRunning     = "running"      // the kickoff turn was sent
	KickoffReplied     = "replied"      // the bot answered it
	KickoffStartFailed = "start_failed" // its harness didn't start
	KickoffNoReply     = "no_reply"     // the turn ended with no answer
)

// SetKickoff records where bot id's kickoff stands, and why it failed ("" when it didn't).
func (s *Store) SetKickoff(id, state, why string) error {
	return s.change(func() error {
		return updateOne(s.db, `UPDATE bots SET kickoff = ?, kickoff_error = ? WHERE id = ?`, state, why, id)
	})
}

// EndFirstRun clears bot id's first run: its next preamble has no first-run rules.
func (s *Store) EndFirstRun(id string) error {
	return s.change(func() error { return updateOne(s.db, `UPDATE bots SET first_run = 0 WHERE id = ?`, id) })
}

// KickoffSent moves bot id's kickoff from starting to running; a turn that already ended and judged it keeps its word.
func (s *Store) KickoffSent(id string) error {
	return s.change(func() error {
		_, err := s.db.Exec(`UPDATE bots SET kickoff = ? WHERE id = ? AND kickoff = ?`, KickoffRunning, id, KickoffStarting)
		return err
	})
}
