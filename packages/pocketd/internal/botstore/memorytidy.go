package botstore

import (
	"cmp"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"time"
)

const (
	ChangeTidied, ChangeMerged = "tidied", "merged"
	ActorTidy                  = "tidy"

	// TidyOpen is a night whose tidy-up the bot may apply but whose turn is not yet known to be sent, TidyAsked one
	// whose turn was sent, and TidyDone one that has been applied or needed none.
	TidyOpen, TidyAsked, TidyDone = "open", "asked", "done"

	// TidyOff is a bot's TidyUp when its owner turned the tidy-up off. Nothing else sets it, so empty is on.
	TidyOff = "off"

	// TidyQuiet is how long a line the owner changed is left alone.
	TidyQuiet = 24 * time.Hour
)

var (
	ErrNoTidyOpen = errors.New("There is no tidy-up to do tonight, or it is done")
	ErrBadTidy    = errors.New("This tidy-up can't be applied")
)

// Merge is lines of one bot's memory that become the one line Text.
type Merge struct {
	IDs  []string
	Text string
}

// Tidy is what one night's tidy-up does: the merges, and the Kept lines it moves to the archive.
type Tidy struct {
	Merge   []Merge
	Archive []string
}

// Tidied is how many merges and archived lines a tidy-up made.
type Tidied struct{ Merged, Archived int }

// MergedLines is a merge as History shows it: the texts it took in and the text it made.
type MergedLines struct {
	From []string `json:"from"`
	Into string   `json:"into"`
}

type tidyDetail struct {
	Merged   []MergedLines `json:"merged"`
	Archived []string      `json:"archived"`
}

func (d tidyDetail) summary() string {
	lines := len(d.Merged) + len(d.Archived)
	text := fmt.Sprintf("Tidied %d lines:", lines)
	if lines == 1 {
		text = "Tidied 1 line:"
	}
	if len(d.Merged) > 0 {
		text += fmt.Sprintf(" %d merged", len(d.Merged))
	}
	if len(d.Archived) > 0 {
		if len(d.Merged) > 0 {
			text += ","
		}
		text += fmt.Sprintf(" %d moved to archive", len(d.Archived))
	}
	return text
}

// TidyCandidates are the facts a tidy-up may touch at now (unix ms): not the archived ones, which the bot ignores
// already, nor one the owner changed within TidyQuiet, which they just decided on.
func TidyCandidates(all []Fact, now int64) []Fact {
	return slices.DeleteFunc(slices.Clone(all), func(f Fact) bool {
		return f.State == FactArchived || f.ChangedAt > f.CreatedAt && now-f.ChangedAt < TidyQuiet.Milliseconds()
	})
}

// MarkTidyAsked records that the turn of bot id's tidy-up for night was sent, unless the bot has tidied since.
func (s *Store) MarkTidyAsked(id, night string) error {
	return s.change(func() error {
		_, err := s.db.Exec(`UPDATE bot_tidy_nights SET state = ? WHERE bot_id = ? AND night = ? AND state = ?`, TidyAsked, id, night, TidyOpen)
		return err
	})
}

// TidyNight is the last night bot id's tidy-up was asked for ("" none), its state and the latest change among the facts offered.
func (s *Store) TidyNight(id string) (night, state string, at int64, err error) {
	err = s.db.QueryRow(`SELECT night, state, at FROM bot_tidy_nights WHERE bot_id = ?`, id).Scan(&night, &state, &at)
	if errors.Is(err, sql.ErrNoRows) {
		err = nil
	}
	return night, state, at, err
}

// SetTidyNight records that bot id's tidy-up for night is in state, with at the latest change among the facts offered
// and offered their ids: the only facts ApplyTidy may touch.
func (s *Store) SetTidyNight(id, night, state string, at int64, offered []string) error {
	raw, _ := json.Marshal(append([]string{}, offered...))
	return s.change(func() error {
		_, err := s.db.Exec(`INSERT INTO bot_tidy_nights (bot_id, night, state, at, offered) VALUES (?, ?, ?, ?, ?)
			ON CONFLICT (bot_id) DO UPDATE SET night = excluded.night, state = excluded.state, at = excluded.at, offered = excluded.offered`,
			id, night, state, at, string(raw))
		return err
	})
}

// ApplyTidy does tidy to bot id's memory as one history entry, and uses up the night it was asked for. Nothing is
// done, and the night stays open to try again, when any part is refused with ErrBadTidy: a line it may not touch
// (archived, changed by the owner within TidyQuiet, not offered when the night was asked for, or New and archived), one in two places, a merge of fewer than two
// lines or to text that isn't a fact. A tidy-up that changes nothing records nothing.
func (s *Store) ApplyTidy(id string, tidy Tidy, now int64) (Tidied, error) {
	var out Tidied
	err := s.memoryChange(id, now, func(tx *sql.Tx) (bool, error) {
		var state, raw string
		if err := tx.QueryRow(`SELECT state, offered FROM bot_tidy_nights WHERE bot_id = ?`, id).Scan(&state, &raw); err != nil && !errors.Is(err, sql.ErrNoRows) {
			return false, err
		} else if state != TidyAsked && state != TidyOpen {
			return false, ErrNoTidyOpen
		}
		var offered []string
		if err := json.Unmarshal([]byte(raw), &offered); err != nil {
			return false, err
		}
		all, err := facts(tx, id, `1`)
		if err != nil {
			return false, err
		}
		candidates := slices.DeleteFunc(TidyCandidates(all, now), func(f Fact) bool { return !slices.Contains(offered, f.ID) })
		plan, err := planTidy(tidy, candidates, now)
		if err != nil {
			return false, err
		}
		out = Tidied{len(plan.merged), len(plan.archived)}
		if out != (Tidied{}) {
			if err := plan.record(tx, id, now); err != nil {
				return false, err
			}
		}
		_, err = tx.Exec(`UPDATE bot_tidy_nights SET state = ? WHERE bot_id = ?`, TidyDone, id)
		return out != Tidied{}, err
	})
	return out, err
}

type merged struct {
	from []Fact
	into Fact
}

type tidyPlan struct {
	merged   []merged
	archived []Fact
}

func badTidy(format string, args ...any) error {
	return fmt.Errorf("%w: %s", ErrBadTidy, fmt.Sprintf(format, args...))
}

func planTidy(tidy Tidy, candidates []Fact, now int64) (tidyPlan, error) {
	byID := map[string]Fact{}
	for _, f := range candidates {
		byID[f.ID] = f
	}
	used := map[string]bool{}
	take := func(id string) (Fact, error) {
		f, ok := byID[id]
		switch {
		case !ok:
			return f, badTidy("fact %s is not one to tidy: it is archived, changed by the owner today, saved since the tidy-up was asked for, or gone", id)
		case used[id]:
			return f, badTidy("fact %s is named twice", id)
		}
		used[id] = true
		return f, nil
	}
	var plan tidyPlan
	for _, m := range tidy.Merge {
		if len(m.IDs) < 2 {
			return plan, badTidy("a merge takes at least two facts")
		}
		text, err := FactText(m.Text)
		if err != nil {
			return plan, badTidy("a merged line is %s", err.Error())
		}
		var from []Fact
		for _, id := range m.IDs {
			f, err := take(id)
			if err != nil {
				return plan, err
			}
			from = append(from, f)
		}
		if slices.ContainsFunc(from, func(f Fact) bool { return f.Project != from[0].Project }) {
			return plan, badTidy("facts of different Projects can't be merged")
		}
		slices.SortStableFunc(from, func(a, b Fact) int { return cmp.Compare(a.CreatedAt, b.CreatedAt) })
		into := Fact{ID: NewID("mem_", 8), Text: text, State: FactKept, SourceKind: from[0].SourceKind, SourceLabel: from[0].SourceLabel,
			CreatedAt: from[0].CreatedAt, ChangedAt: now, Project: from[0].Project}
		if slices.ContainsFunc(from, func(f Fact) bool { return f.State == FactNew }) {
			into.State = FactNew
		}
		plan.merged = append(plan.merged, merged{from, into})
	}
	for _, id := range tidy.Archive {
		f, err := take(id)
		if err != nil {
			return plan, err
		}
		if f.State != FactKept {
			return plan, badTidy("fact %s is New: the owner decides on those", id)
		}
		plan.archived = append(plan.archived, f)
	}
	return plan, nil
}

// record writes the plan as one group of history rows, the facts it makes and the detail that shows it as one entry.
func (p tidyPlan) record(tx *sql.Tx, id string, now int64) error {
	group := NewID("tdy_", 8)
	var detail tidyDetail
	for _, m := range p.merged {
		lines := MergedLines{Into: m.into.Text}
		for _, f := range m.from {
			f := f
			if err := recordIn(tx, group, id, f.ID, ChangeMerged, ActorTidy, &f, nil, now); err != nil {
				return err
			}
			lines.From = append(lines.From, f.Text)
		}
		if err := recordIn(tx, group, id, m.into.ID, ChangeAdded, ActorTidy, nil, &m.into, now); err != nil {
			return err
		}
		detail.Merged = append(detail.Merged, lines)
	}
	for _, f := range p.archived {
		after := f
		after.State, after.ChangedAt = FactArchived, now
		if err := recordIn(tx, group, id, f.ID, ChangeArchived, ActorTidy, &f, &after, now); err != nil {
			return err
		}
		detail.Archived = append(detail.Archived, f.Text)
	}
	raw, _ := json.Marshal(detail)
	_, err := tx.Exec(`INSERT INTO bot_memory_tidies (id, bot_id, detail) VALUES (?, ?, ?)`, group, id, string(raw))
	return err
}

// tidyEntry is the history entry of tidy group, whose last row is rep: its detail, and whether every line of it is the
// latest change to its fact.
func tidyEntry(tx *sql.Tx, id, group string, rep MemoryEntry) (MemoryEntry, error) {
	var raw string
	if err := tx.QueryRow(`SELECT detail FROM bot_memory_tidies WHERE id = ? AND bot_id = ?`, group, id).Scan(&raw); err != nil {
		return rep, err
	}
	var d tidyDetail
	if err := json.Unmarshal([]byte(raw), &d); err != nil {
		return rep, err
	}
	undoable, err := tidyUndoable(tx, group)
	rep.ID, rep.FactID, rep.Change, rep.Actor, rep.Text, rep.Source = group, "", ChangeTidied, ActorTidy, d.summary(), ""
	rep.Merged, rep.Archived, rep.Undoable = d.Merged, d.Archived, undoable
	return rep, err
}

// tidyUndoable is whether every line of tidy group is the latest change to its fact.
func tidyUndoable(q querier, group string) (bool, error) {
	var stale int
	err := q.QueryRow(`SELECT COUNT(*) FROM bot_memory_history h WHERE h.tidy_id = ?
		AND h.rowid != (SELECT MAX(l.rowid) FROM bot_memory_history l WHERE l.fact_id = h.fact_id)`, group).Scan(&stale)
	return stale == 0, err
}

// undoTidy puts back every fact tidy group changed, as it was, and takes the group out of the history.
func undoTidy(tx *sql.Tx, id, group string) error {
	if undoable, err := tidyUndoable(tx, group); err != nil {
		return err
	} else if !undoable {
		return ErrNotLatest
	}
	rows, err := tx.Query(`SELECT fact_id, before FROM bot_memory_history WHERE tidy_id = ? ORDER BY rowid DESC`, group)
	if err != nil {
		return err
	}
	type undo struct {
		factID string
		before sql.NullString
	}
	var undos []undo
	for rows.Next() {
		var u undo
		if err := rows.Scan(&u.factID, &u.before); err != nil {
			rows.Close()
			return err
		}
		undos = append(undos, u)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	rows.Close()
	for _, u := range undos {
		if _, err := tx.Exec(`DELETE FROM bot_memory WHERE id = ?`, u.factID); err != nil {
			return err
		}
		if u.before.Valid {
			var f Fact
			if err := json.Unmarshal([]byte(u.before.String), &f); err != nil {
				return err
			}
			if err := putFact(tx, id, f); err != nil {
				return err
			}
		}
	}
	if _, err := tx.Exec(`DELETE FROM bot_memory_history WHERE tidy_id = ?`, group); err != nil {
		return err
	}
	_, err = tx.Exec(`DELETE FROM bot_memory_tidies WHERE id = ?`, group)
	return err
}
