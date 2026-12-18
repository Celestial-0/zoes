package botstore

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"regexp"
	"strings"
	"unicode/utf8"
)

// DraftMemory is a lesson a bot suggests from its owner's correction. While open or dismissed it is no fact: nothing
// reads it until the owner accepts it.
const DraftMemory = "memory"

// MaxQuote is the most characters of the owner's words a lesson keeps.
const MaxQuote = 1000

// MemoryDraft is a suggested lesson: Text as the fact would read, for Project ("" every Project), from the owner's
// words Quote. Replaces names the fact it would change, and Previous is that fact's text when it was suggested.
type MemoryDraft struct {
	Text     string `json:"text"`
	Project  string `json:"project,omitempty"`
	Replaces string `json:"replaces,omitempty"`
	Previous string `json:"previous,omitempty"`
	Quote    string `json:"quote"`
}

var (
	// ErrOneOff refuses a lesson from words that ask for something once.
	ErrOneOff = errors.New("These words ask for an exception this once: there is no lesson to keep")
	// ErrBadQuote refuses a lesson with no words of the owner's, or too many.
	ErrBadQuote = fmt.Errorf("A lesson quotes the owner's words, at most %d characters", MaxQuote)
	// ErrFactChanged refuses a lesson whose fact was edited since it was suggested.
	ErrFactChanged = errors.New("The fact this lesson replaces changed since: dismiss it and ask again")
	// ErrRemembered refuses a lesson the bot already keeps.
	ErrRemembered = errors.New("This is already in memory")
)

// oneOff matches words that ask for an exception rather than a rule.
var oneOff = regexp.MustCompile(`(?i)\b(this once|just once|this time|for now|one[- ]off)\b`)

// OneOff says whether quote asks for something once rather than from now on.
func OneOff(quote string) bool { return oneOff.MatchString(strings.Join(strings.Fields(quote), " ")) }

// SuggestMemory saves d as an open lesson of bot id, and says whether it made one: a lesson with the same text (any
// case) as another open or dismissed one returns that one. It refuses a lesson the bot keeps already, one from
// words that ask for an exception, one for a Project the bot doesn't work in, and one that replaces a fact that is
// archived or gone; it fills Previous from the fact it replaces.
func (s *Store) SuggestMemory(id string, d MemoryDraft, now int64) (Draft, bool, error) {
	text, err := FactText(d.Text)
	if err != nil {
		return Draft{}, false, err
	}
	d.Text, d.Quote = text, strings.TrimSpace(d.Quote)
	switch {
	case d.Quote == "" || utf8.RuneCountInString(d.Quote) > MaxQuote:
		return Draft{}, false, ErrBadQuote
	case OneOff(d.Quote):
		return Draft{}, false, ErrOneOff
	}
	var out Draft
	made := false
	err = s.change(func() error {
		if _, err := s.Bot(id); err != nil {
			return err
		}
		if err := inProjects(s.db, id, d.Project); err != nil {
			return err
		}
		if d.Replaces != "" {
			old, err := scanFact(s.db.QueryRow(`SELECT `+factCols+` FROM bot_memory WHERE bot_id = ? AND id = ? AND state != ?`, id, d.Replaces, FactArchived))
			if errors.Is(err, sql.ErrNoRows) {
				return ErrUnknownFact
			} else if err != nil {
				return err
			}
			d.Previous = old.Text
		}
		var kept int
		if err := s.db.QueryRow(`SELECT COUNT(*) FROM bot_memory WHERE bot_id = ? AND state != ? AND text = ? COLLATE NOCASE`, id, FactArchived, d.Text).Scan(&kept); err != nil {
			return err
		} else if kept > 0 {
			return ErrRemembered
		}
		row := s.db.QueryRow(`SELECT `+draftCols+` FROM bot_drafts WHERE proposer_bot = ? AND kind = ? AND status IN ('open', 'dismissed')
			AND json_extract(body, '$.text') = ? COLLATE NOCASE ORDER BY created_at DESC LIMIT 1`, id, DraftMemory, d.Text)
		if out, err = scanDraft(row, now); err == nil && out.Status != DraftExpired {
			return errNoChange
		} else if err != nil && !errors.Is(err, sql.ErrNoRows) {
			return err
		}
		body := mustJSON(d)
		out = Draft{ID: NewID("drf_", 10), Proposer: id, Kind: DraftMemory, Status: DraftOpen, Why: d.Quote, Body: body, CreatedAt: now, ExpiresAt: now + DraftTTL}
		made = true
		_, err := s.db.Exec(`INSERT INTO bot_drafts (id, proposer_bot, kind, body, why, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?)`,
			out.ID, id, DraftMemory, string(body), out.Why, now, out.ExpiresAt)
		return err
	})
	if errors.Is(err, errNoChange) {
		err = nil
	}
	return out, made, err
}

func init() { draftAcceptors[DraftMemory] = acceptMemory }

// acceptMemory keeps the lesson as the owner accepted it, as one change to the bot's memory they can undo: an edit of
// the fact it replaces (which must still be in memory), else a new Kept fact unless the bot keeps that text already.
// MEMORY.md is staged, and shown once the rows commit.
func acceptMemory(s *Store, tx *sql.Tx, bot string, body json.RawMessage, now int64, show *[]stagedFile) (DraftResult, []string, error) {
	var d MemoryDraft
	if err := json.Unmarshal(body, &d); err != nil {
		return DraftResult{}, nil, fmt.Errorf("reading the lesson: %w", err)
	}
	text, err := FactText(d.Text)
	if err != nil {
		return DraftResult{}, nil, err
	}
	if err := inProjects(tx, bot, d.Project); err != nil {
		return DraftResult{}, nil, err
	}
	if err := s.adoptNotes(tx, bot, now); err != nil {
		return DraftResult{}, nil, err
	}
	if d.Replaces != "" {
		before, err := scanFact(tx.QueryRow(`SELECT `+factCols+` FROM bot_memory WHERE bot_id = ? AND id = ? AND state != ?`, bot, d.Replaces, FactArchived))
		if errors.Is(err, sql.ErrNoRows) {
			return DraftResult{}, nil, ErrUnknownFact
		} else if err != nil {
			return DraftResult{}, nil, err
		}
		if before.Text != d.Previous {
			return DraftResult{}, nil, ErrFactChanged
		}
		after := before
		after.Text, after.State, after.ChangedAt = text, FactKept, now
		if d.Project != "" {
			after.Project = d.Project
		}
		if err := record(tx, bot, before.ID, ChangeEdited, ActorOwner, &before, &after, now); err != nil {
			return DraftResult{}, nil, err
		}
	} else {
		var kept int
		if err := tx.QueryRow(`SELECT COUNT(*) FROM bot_memory WHERE bot_id = ? AND state != ? AND text = ? COLLATE NOCASE`, bot, FactArchived, text).Scan(&kept); err != nil {
			return DraftResult{}, nil, err
		}
		if kept == 0 {
			f := Fact{ID: NewID("mem_", 8), Text: text, State: FactKept, SourceKind: SourceChat, SourceLabel: "your correction", CreatedAt: now, ChangedAt: now, Project: d.Project}
			if err := record(tx, bot, f.ID, ChangeAdded, ActorOwner, nil, &f, now); err != nil {
				return DraftResult{}, nil, err
			}
		}
	}
	notes, err := renderMemory(tx, bot)
	if err != nil {
		return DraftResult{}, nil, err
	}
	f, drop, err := stageFile(BotDir(s.state, bot), "MEMORY.md", []byte(notes))
	var made []string
	if drop != "" {
		made = []string{drop}
	}
	if err != nil {
		return DraftResult{}, made, err
	}
	*show = append(*show, f)
	return DraftResult{BotIDs: []string{bot}}, made, nil
}
