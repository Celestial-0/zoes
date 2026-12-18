package botstore

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"path/filepath"
	"strings"
	"time"
	"unicode/utf8"
)

// A fact's states, where it came from, the changes made to it and who made them.
const (
	FactNew, FactKept, FactArchived = "new", "kept", "archived"

	SourceChat, SourceRun, SourceTicket, SourceBot, SourceOwner = "chat", "run", "ticket", "bot", "owner"

	ChangeAdded, ChangeKept, ChangeArchived, ChangeEdited, ChangeForgotten = "added", "kept", "archived", "edited", "forgotten"

	ActorBot, ActorOwner = "bot", "owner"

	// MaxFact is the most characters a fact holds.
	MaxFact = 300
	// MemoryHistoryShown is how many changes Memory gives, newest first.
	MemoryHistoryShown = 200
)

var (
	ErrBadFact      = fmt.Errorf("A fact is one line of at most %d characters", MaxFact)
	ErrUnknownFact  = errors.New("This fact no longer exists")
	ErrUnknownEntry = errors.New("This memory change no longer exists")
	ErrNotLatest    = errors.New("Only the latest change to a fact can be undone")
)

// Fact is one line of a bot's memory. Its JSON is how a history entry keeps it.
type Fact struct {
	ID          string `json:"id"`
	Text        string `json:"text"`
	State       string `json:"state"`
	SourceKind  string `json:"sourceKind"`
	SourceLabel string `json:"sourceLabel"`
	CreatedAt   int64  `json:"createdAt"`
	ChangedAt   int64  `json:"changedAt"`
	Project     string `json:"project,omitempty"` // project id; "" for every Project the bot works in
}

// MemoryEntry is one change to a fact. Text is the fact's text after it, or before it for a forget, and
// Source the label of where the fact came from. Undoable is whether it is the latest change to its fact.
// A tidy-up is one entry with no fact: Text says what it did, Merged and Archived which lines, and it is
// Undoable while each of them is the latest change to its fact.
type MemoryEntry struct {
	ID, FactID, Change, Actor, Text, Source string
	At                                      int64
	Undoable                                bool
	Merged                                  []MergedLines
	Archived                                []string
}

// FactSet is the owner's change to a fact: a new state, a new text, a new Project (non-nil; "" for all), or forgetting it.
type FactSet struct {
	State, Text string
	Project     *string
	Forget      bool
}

// FactText is text as a fact: trimmed, one line of at most MaxFact characters.
func FactText(text string) (string, error) {
	text = strings.TrimSpace(text)
	if text == "" || strings.ContainsAny(text, "\r\n") || utf8.RuneCountInString(text) > MaxFact {
		return "", ErrBadFact
	}
	return text, nil
}

const factCols = `id, text, state, source_kind, source_label, created_at, changed_at, project`

func scanFact(row interface{ Scan(...any) error }) (Fact, error) {
	var f Fact
	err := row.Scan(&f.ID, &f.Text, &f.State, &f.SourceKind, &f.SourceLabel, &f.CreatedAt, &f.ChangedAt, &f.Project)
	return f, err
}

// Memory is bot id's facts, newest first, and its latest changes, newest first, read in one transaction so a change
// committing meanwhile shows in both or neither. A bot's first read adopts the MEMORY.md it wrote itself.
func (s *Store) Memory(id string) (all []Fact, history []MemoryEntry, err error) {
	if _, err := s.Bot(id); err != nil {
		return nil, nil, err
	}
	if !s.ro {
		s.mu.Lock()
		defer s.mu.Unlock()
	}
	err = s.inTx(func(tx *sql.Tx) error {
		if !s.ro {
			if err := s.adoptNotes(tx, id, time.Now().UnixMilli()); err != nil {
				return err
			}
		}
		if all, err = facts(tx, id, `1`); err != nil {
			return err
		}
		history, err = memoryHistory(tx, id)
		return err
	})
	return all, history, err
}

func memoryHistory(tx *sql.Tx, id string) ([]MemoryEntry, error) {
	// A tidy-up's rows come as the one row that is its last.
	rows, err := tx.Query(`SELECT h.id, h.fact_id, h.change, h.actor, COALESCE(h.after, h.before), h.at,
		h.rowid = (SELECT MAX(l.rowid) FROM bot_memory_history l WHERE l.fact_id = h.fact_id), h.tidy_id
		FROM bot_memory_history h WHERE h.bot_id = ? AND (h.tidy_id = '' OR h.rowid = (SELECT MAX(g.rowid) FROM bot_memory_history g WHERE g.tidy_id = h.tidy_id))
		ORDER BY h.rowid DESC LIMIT ?`, id, MemoryHistoryShown)
	if err != nil {
		return nil, err
	}
	var history []MemoryEntry
	var tidies []string
	for rows.Next() {
		var e MemoryEntry
		var fact, tidy string
		if err := rows.Scan(&e.ID, &e.FactID, &e.Change, &e.Actor, &fact, &e.At, &e.Undoable, &tidy); err != nil {
			rows.Close()
			return nil, err
		}
		var f Fact
		if err := json.Unmarshal([]byte(fact), &f); err != nil {
			rows.Close()
			return nil, err
		}
		e.Text, e.Source = f.Text, f.SourceLabel
		history = append(history, e)
		tidies = append(tidies, tidy)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return nil, err
	}
	rows.Close()
	for i, group := range tidies {
		if group == "" {
			continue
		}
		if history[i], err = tidyEntry(tx, id, group, history[i]); err != nil {
			return nil, err
		}
	}
	return history, nil
}

// facts is bot id's facts that match where with args, newest first.
func facts(q querier, id, where string, args ...any) ([]Fact, error) {
	rows, err := q.Query(`SELECT `+factCols+` FROM bot_memory WHERE bot_id = ? AND `+where+` ORDER BY created_at DESC, rowid DESC`, append([]any{id}, args...)...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Fact
	for rows.Next() {
		f, err := scanFact(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, f)
	}
	return out, rows.Err()
}

// Remember saves text as a New fact of bot id for every Project, from source kind and label, and says whether it added
// one: the same text (any case) as a fact not archived adds none.
func (s *Store) Remember(id, text, kind, label string, now int64) (Fact, bool, error) {
	return s.RememberIn(id, "", text, kind, label, now)
}

// RememberIn is Remember for a fact that holds only in Project project ("" for all).
func (s *Store) RememberIn(id, project, text, kind, label string, now int64) (Fact, bool, error) {
	text, err := FactText(text)
	if err != nil {
		return Fact{}, false, err
	}
	var f Fact
	added := false
	err = s.memoryChange(id, now, func(tx *sql.Tx) (bool, error) {
		f, err = scanFact(tx.QueryRow(`SELECT `+factCols+` FROM bot_memory WHERE bot_id = ? AND state != ? AND text = ? COLLATE NOCASE`,
			id, FactArchived, text))
		if !errors.Is(err, sql.ErrNoRows) {
			return false, err
		}
		f = Fact{ID: NewID("mem_", 8), Text: text, State: FactNew, SourceKind: kind, SourceLabel: label, CreatedAt: now, ChangedAt: now, Project: project}
		added = true
		return true, record(tx, id, f.ID, ChangeAdded, ActorBot, nil, &f, now)
	})
	return f, added, err
}

// EditNotes applies the owner's lines in one transaction. Matching unchanged lines first keeps
// their identities and sources when another line is inserted or removed.
func (s *Store) EditNotes(id string, previous, lines []string, now int64) error {
	wanted := make(map[string]string, len(lines))
	for _, line := range lines {
		text, err := FactText(line)
		if err != nil {
			return err
		}
		key := strings.ToLower(text)
		if _, dup := wanted[key]; dup {
			return errors.New("Keep only one copy of each memory note")
		}
		wanted[key] = text
	}
	return s.memoryChange(id, now, func(tx *sql.Tx) (bool, error) {
		current, err := facts(tx, id, `state != '`+FactArchived+`'`)
		if err != nil {
			return false, err
		}
		stale := errors.New("Memory changed. Reopen the editor to see the latest notes")
		if len(current) != len(previous) {
			return false, stale
		}
		unchanged := make(map[string]bool)
		for i, fact := range current {
			if previous[len(current)-1-i] != fact.Text {
				return false, stale
			}
			if k := strings.ToLower(fact.Text); wanted[k] == fact.Text {
				unchanged[fact.ID] = true
				delete(wanted, k)
			}
		}
		for i, before := range current {
			if unchanged[before.ID] {
				continue
			}
			after, change := before, ChangeArchived
			after.State, after.ChangedAt = FactArchived, now
			if j := len(current) - 1 - i; j < len(lines) {
				key := strings.ToLower(strings.TrimSpace(lines[j]))
				if text, ok := wanted[key]; ok {
					after.Text, after.State, change = text, before.State, ChangeEdited
					delete(wanted, key)
				}
			}
			if err := record(tx, id, before.ID, change, ActorOwner, &before, &after, now); err != nil {
				return false, err
			}
		}
		for _, line := range lines {
			text, ok := wanted[strings.ToLower(strings.TrimSpace(line))]
			if !ok {
				continue
			}
			f := Fact{ID: NewID("mem_", 8), Text: text, State: FactKept, SourceKind: SourceOwner, CreatedAt: now, ChangedAt: now}
			if err := record(tx, id, f.ID, ChangeAdded, ActorOwner, nil, &f, now); err != nil {
				return false, err
			}
		}
		return true, nil
	})
}

// SetFact applies the owner's change to fact factID of bot id. A change that leaves the fact as it was records nothing.
func (s *Store) SetFact(id, factID string, set FactSet, now int64) error {
	if set.Text != "" {
		text, err := FactText(set.Text)
		if err != nil {
			return err
		}
		set.Text = text
	}
	return s.memoryChange(id, now, func(tx *sql.Tx) (bool, error) {
		before, err := scanFact(tx.QueryRow(`SELECT `+factCols+` FROM bot_memory WHERE bot_id = ? AND id = ?`, id, factID))
		if errors.Is(err, sql.ErrNoRows) {
			return false, ErrUnknownFact
		} else if err != nil {
			return false, err
		}
		if set.Forget {
			return true, record(tx, id, factID, ChangeForgotten, ActorOwner, &before, nil, now)
		}
		after, change := before, ChangeEdited
		switch {
		case set.Project != nil:
			if err := inProjects(tx, id, *set.Project); err != nil {
				return false, err
			}
			after.Project = *set.Project
		case set.Text != "":
			after.Text = set.Text
		case set.State == FactKept:
			after.State, change = FactKept, ChangeKept
		case set.State == FactArchived:
			after.State, change = FactArchived, ChangeArchived
		default:
			return false, ErrBadFact
		}
		if after == before {
			return false, nil
		}
		after.ChangedAt = now
		return true, record(tx, id, factID, change, ActorOwner, &before, &after, now)
	})
}

// ErrNotBotProject refuses a fact scoped to a Project its bot doesn't work in.
var ErrNotBotProject = errors.New("This bot doesn't work in that Project")

// inProjects refuses a project that is neither "" nor one of bot id's Projects.
func inProjects(q querier, id, project string) error {
	if project == "" {
		return nil
	}
	var in bool
	if err := q.QueryRow(`SELECT EXISTS (SELECT 1 FROM bot_projects WHERE bot_id = ? AND project_id = ?)`, id, project).Scan(&in); err != nil {
		return err
	}
	if !in {
		return ErrNotBotProject
	}
	return nil
}

// UndoMemory takes back change entryID of bot id, which must be the latest change to its fact: the fact goes back to
// how it was before (none: it goes), and the change leaves the history, so the one before it is the latest again.
func (s *Store) UndoMemory(id, entryID string, now int64) error {
	return s.memoryChange(id, now, func(tx *sql.Tx) (bool, error) {
		var factID string
		var before sql.NullString
		var latest bool
		var tidied int
		if err := tx.QueryRow(`SELECT COUNT(*) FROM bot_memory_tidies WHERE id = ? AND bot_id = ?`, entryID, id).Scan(&tidied); err != nil {
			return false, err
		} else if tidied > 0 {
			return true, undoTidy(tx, id, entryID)
		}
		err := tx.QueryRow(`SELECT h.fact_id, h.before, h.rowid = (SELECT MAX(l.rowid) FROM bot_memory_history l WHERE l.fact_id = h.fact_id)
			FROM bot_memory_history h WHERE h.bot_id = ? AND h.id = ? AND h.tidy_id = ''`, id, entryID).Scan(&factID, &before, &latest)
		switch {
		case errors.Is(err, sql.ErrNoRows):
			return false, ErrUnknownEntry
		case err != nil:
			return false, err
		case !latest:
			return false, ErrNotLatest
		}
		if _, err := tx.Exec(`DELETE FROM bot_memory WHERE id = ?`, factID); err != nil {
			return false, err
		}
		if before.Valid {
			var f Fact
			if err := json.Unmarshal([]byte(before.String), &f); err != nil {
				return false, err
			}
			if err := putFact(tx, id, f); err != nil {
				return false, err
			}
		}
		_, err = tx.Exec(`DELETE FROM bot_memory_history WHERE id = ?`, entryID)
		return true, err
	})
}

// record puts the fact as it is after a change in bot_memory (none: it goes) and adds the change to the history.
func record(tx *sql.Tx, id, factID, change, actor string, before, after *Fact, now int64) error {
	return recordIn(tx, "", id, factID, change, actor, before, after, now)
}

// recordIn is record for a change that is part of tidy-up group tidy, "" for none.
func recordIn(tx *sql.Tx, tidy, id, factID, change, actor string, before, after *Fact, now int64) error {
	if _, err := tx.Exec(`DELETE FROM bot_memory WHERE id = ?`, factID); err != nil {
		return err
	}
	if after != nil {
		if err := putFact(tx, id, *after); err != nil {
			return err
		}
	}
	_, err := tx.Exec(`INSERT INTO bot_memory_history (id, bot_id, fact_id, change, actor, before, after, at, tidy_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		NewID("mch_", 8), id, factID, change, actor, factJSON(before), factJSON(after), now, tidy)
	return err
}

func putFact(tx *sql.Tx, id string, f Fact) error {
	_, err := tx.Exec(`INSERT INTO bot_memory (`+factCols+`, bot_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		f.ID, f.Text, f.State, f.SourceKind, f.SourceLabel, f.CreatedAt, f.ChangedAt, f.Project, id)
	return err
}

func factJSON(f *Fact) any {
	if f == nil {
		return nil
	}
	b, _ := json.Marshal(f)
	return string(b)
}

// memoryChange runs fn in one transaction on bot id's memory, then rewrites MEMORY.md from the New and Kept facts once
// that commits. It rewrites the file even when fn changed nothing or found its fact or change gone, so retrying a
// change whose file write failed puts the file right. A bot's first change keeps the MEMORY.md it wrote before pocketd kept its memory.
func (s *Store) memoryChange(id string, now int64, fn func(tx *sql.Tx) (bool, error)) error {
	return s.change(func() error {
		if _, err := s.Bot(id); err != nil {
			return err
		}
		var body string
		var gone error
		err := s.inTx(func(tx *sql.Tx) error {
			if err := s.adoptNotes(tx, id, now); err != nil {
				return err
			}
			if _, err := fn(tx); errors.Is(err, ErrUnknownFact) || errors.Is(err, ErrUnknownEntry) {
				gone = err
			} else if err != nil {
				return err
			}
			var err error
			body, err = renderMemory(tx, id)
			return err
		})
		if err != nil {
			return err
		}
		if err := replaceFile(s.Dir(id), "MEMORY.md", []byte(body)); err != nil {
			return fmt.Errorf("writing MEMORY.md: %w", err)
		}
		return gone
	})
}

// renderMemory is MEMORY.md for bot id: its New and Kept facts, oldest first, one per line.
func renderMemory(tx *sql.Tx, id string) (string, error) {
	shown, err := facts(tx, id, `state != '`+FactArchived+`'`)
	if err != nil {
		return "", err
	}
	var b strings.Builder
	for i := len(shown) - 1; i >= 0; i-- {
		b.WriteString("- " + shown[i].Text + projectNote(tx, shown[i].Project) + "\n")
	}
	return b.String(), nil
}

// projectNote is how MEMORY.md marks a fact of Project project: "" for every Project.
func projectNote(q querier, project string) string {
	if project == "" {
		return ""
	}
	return " (only in Project " + ProjectName(q, project) + ")"
}

// ProjectName is the folder name of Project id, or id itself when it is gone.
func ProjectName(q querier, id string) string {
	var path string
	if err := q.QueryRow(`SELECT path FROM projects WHERE id = ?`, id).Scan(&path); err != nil || path == "" {
		return id
	}
	return filepath.Base(path)
}

// MaxRecalled is the most facts a worker's preamble quotes.
const MaxRecalled = 40

// Recall is what a worker of bot id in Project project ("" for none) is told it remembers: its facts not archived that
// hold in every Project or in project, newest first, at most MaxRecalled. A worker with no Project gets no fact of one.
func (s *Store) Recall(id, project string) ([]Fact, error) {
	all, err := facts(s.db, id, `state != ? AND (project = '' OR project = ?)`, FactArchived, project)
	if len(all) > MaxRecalled {
		all = all[:MaxRecalled]
	}
	return all, err
}

// adoptNotes makes each line of the MEMORY.md a bot wrote itself a Kept fact, once per bot, so pocketd's first rewrite
// of the file loses none of it.
func (s *Store) adoptNotes(tx *sql.Tx, id string, now int64) error {
	res, err := tx.Exec(`UPDATE bots SET memory_adopted = 1 WHERE id = ? AND memory_adopted = 0`, id)
	if err != nil {
		return err
	}
	if n, err := res.RowsAffected(); err != nil || n == 0 {
		return err
	}
	notes, err := readPlain(s.Dir(id), "MEMORY.md")
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	} else if err != nil {
		return fmt.Errorf("reading %s: %w", filepath.Join(id, "MEMORY.md"), err)
	}
	for line := range strings.Lines(string(notes)) {
		text := strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(line), "- "))
		if text == "" {
			continue
		}
		f := Fact{ID: NewID("mem_", 8), Text: text, State: FactKept, SourceKind: SourceChat, SourceLabel: "MEMORY.md", CreatedAt: now, ChangedAt: now}
		if err := putFact(tx, id, f); err != nil {
			return err
		}
	}
	return nil
}
