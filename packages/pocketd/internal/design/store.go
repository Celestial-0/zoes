// Package design keeps Zoes Design's library in pocketd.db: folders, designs, and each design's append-only
// revisions. It knows nothing of websockets or the registry; the caller resolves a project before it asks for a write
// and the store checks the project is still there inside the transaction.
package design

import (
	"database/sql"
	"encoding/base64"
	"errors"
	"fmt"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode"
	"unicode/utf8"

	"github.com/google/uuid"
)

const (
	// MaxDocument is the most bytes of HTML one revision holds, decoded.
	MaxDocument = 512 << 10
	// MaxName is the most characters a folder's name has.
	MaxName = 60
	// MaxTitle is the most characters kept of a design's title.
	MaxTitle = 200
	// PageSize is the most designs List returns at once.
	PageSize = 100
	// MaxMove is the most designs one move or new folder takes.
	MaxMove = 500
	// Reserved is the name of the view of designs in no folder.
	Reserved = "Unfiled"

	keepRevisions = 50
	versionKey    = "design.catalogVersion"
)

var (
	ErrInvalid  = errors.New("That isn't a valid design request")
	ErrNotFound = errors.New("That design or folder doesn't exist anymore")
	// ErrConflict: the catalog or the design changed since the caller read it.
	ErrConflict  = errors.New("The designs changed; refresh and try again")
	ErrTooLarge  = errors.New("That page is over 512 KB")
	ErrNoProject = errors.New("That page's folder isn't in a project anymore")
)

type Folder struct {
	ID        string
	Name      string
	CreatedAt int64
}

// Summary is a design without its document. ProjectID is nil once its project was removed, FolderID when it is
// Unfiled.
type Summary struct {
	ID           string
	ProjectID    *string
	FolderID     *string
	Title        string
	ContentRev   int64
	OriginHostID string
	CreatedAt    int64
	UpdatedAt    int64
}

type Page struct {
	CatalogVersion int64
	Folders        []Folder
	Designs        []Summary
	// Next is the cursor of the following page, empty on the last.
	Next string
}

// Result is what a write persisted. Changed is false for a write that found nothing to do.
type Result struct {
	DesignID       string
	FolderID       string
	ContentRev     int64
	CatalogVersion int64
	Changed        bool
}

// Author says who wrote a revision: Kind is "user" or "agent", Ref the device or the agent session.
type Author struct {
	Kind string
	Ref  string
}

// Import is a page an agent rendered, saved as a new design.
type Import struct {
	AgentID   string
	CallID    string
	ProjectID string
	Title     string
	HTML      []byte
}

// Event says the catalog moved. DesignID and ContentRev are set only for a content change.
type Event struct {
	CatalogVersion int64
	DesignID       string
	ContentRev     int64
}

type Store struct {
	db     *sql.DB
	hostID string
	now    func() time.Time
	newID  func() string

	// commit serialises writes from Begin through publish, so events leave in commit order.
	commit sync.Mutex

	mu   sync.Mutex
	seen int64
	subs map[*subscriber]struct{}
}

// Open takes the design tables of db, which statedb migrated. hostID is this daemon's id, kept on what it creates.
func Open(db *sql.DB, hostID string) (*Store, error) {
	s := &Store{db: db, hostID: hostID, now: time.Now, newID: newV7, subs: map[*subscriber]struct{}{}}
	if _, err := db.Exec(`INSERT OR IGNORE INTO meta (key, value) VALUES (?, '1')`, versionKey); err != nil {
		return nil, fmt.Errorf("design: %w", err)
	}
	v, err := version(db)
	if err != nil {
		return nil, fmt.Errorf("design: %w", err)
	}
	s.seen = v
	return s, nil
}

func newV7() string {
	id, err := uuid.NewV7()
	if err != nil {
		panic(err)
	}
	return id.String()
}

type queryer interface {
	QueryRow(query string, args ...any) *sql.Row
}

func version(q queryer) (int64, error) {
	var v int64
	err := q.QueryRow(`SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?`, versionKey).Scan(&v)
	if errors.Is(err, sql.ErrNoRows) {
		return 1, nil
	}
	return v, err
}

func bump(tx *sql.Tx) (int64, error) {
	if _, err := tx.Exec(`INSERT INTO meta (key, value) VALUES (?, '2') ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + 1`, versionKey); err != nil {
		return 0, err
	}
	return version(tx)
}

func validID(id string) bool {
	u, err := uuid.Parse(id)
	return err == nil && u.String() == id
}

// fold is the key two names share when they differ only by case.
func fold(s string) string {
	var b strings.Builder
	for _, r := range s {
		low := r
		for f := unicode.SimpleFold(r); f != r; f = unicode.SimpleFold(f) {
			low = min(low, f)
		}
		b.WriteRune(low)
	}
	return b.String()
}

// cleanName is the name trimmed, or ErrInvalid when it can't name a folder.
func cleanName(name string) (string, error) {
	name = strings.TrimSpace(name)
	n := utf8.RuneCountInString(name)
	if !utf8.ValidString(name) || n == 0 || n > MaxName || strings.IndexFunc(name, unicode.IsControl) >= 0 || fold(name) == fold(Reserved) {
		return "", ErrInvalid
	}
	return name, nil
}

func cleanIDs(ids []string) ([]string, error) {
	if len(ids) == 0 || len(ids) > MaxMove {
		return nil, ErrInvalid
	}
	seen := make(map[string]bool, len(ids))
	out := make([]string, 0, len(ids))
	for _, id := range ids {
		if !validID(id) {
			return nil, ErrInvalid
		}
		if !seen[id] {
			seen[id] = true
			out = append(out, id)
		}
	}
	return out, nil
}

func cleanTitle(title string) string {
	title = strings.TrimSpace(strings.ToValidUTF8(title, ""))
	if r := []rune(title); len(r) > MaxTitle {
		title = string(r[:MaxTitle])
	}
	if title == "" {
		return "Untitled"
	}
	return title
}

func checkDocument(doc []byte) error {
	switch {
	case len(doc) > MaxDocument:
		return ErrTooLarge
	case len(doc) == 0 || !utf8.Valid(doc):
		return ErrInvalid
	}
	return nil
}

// write runs change in one transaction and, once it committed, announces the event it returns.
func (s *Store) write(change func(tx *sql.Tx) (Result, *Event, error)) (Result, error) {
	s.commit.Lock()
	defer s.commit.Unlock()
	tx, err := s.db.Begin()
	if err != nil {
		return Result{}, err
	}
	defer tx.Rollback()
	r, ev, err := change(tx)
	if err != nil {
		return Result{}, err
	}
	if err := tx.Commit(); err != nil {
		return Result{}, err
	}
	if ev != nil {
		s.publish(*ev)
	}
	return r, nil
}

// expect fails with ErrConflict unless the catalog is at v.
func expect(tx *sql.Tx, v int64) (int64, error) {
	cur, err := version(tx)
	if err != nil {
		return 0, err
	}
	if cur != v {
		return 0, ErrConflict
	}
	return cur, nil
}

// ByOrigin finds the design the call of an agent was saved as.
func (s *Store) ByOrigin(agentID, callID string) (Result, bool, error) {
	tx, err := s.db.Begin()
	if err != nil {
		return Result{}, false, err
	}
	defer tx.Rollback()
	r, ok, err := byOrigin(tx, agentID, callID)
	return r, ok, err
}

func byOrigin(tx *sql.Tx, agentID, callID string) (Result, bool, error) {
	var r Result
	err := tx.QueryRow(`SELECT d.id, d.content_rev FROM design_origins o JOIN designs d ON d.id = o.design_id WHERE o.agent_id = ? AND o.call_id = ?`,
		agentID, callID).Scan(&r.DesignID, &r.ContentRev)
	if errors.Is(err, sql.ErrNoRows) {
		return Result{}, false, nil
	}
	if err != nil {
		return Result{}, false, err
	}
	r.CatalogVersion, err = version(tx)
	return r, true, err
}

// Import saves a page as a new design in the project, or returns the design the same call was saved as before.
func (s *Store) Import(in Import) (Result, error) {
	if in.AgentID == "" || in.CallID == "" || in.ProjectID == "" {
		return Result{}, ErrInvalid
	}
	if err := checkDocument(in.HTML); err != nil {
		return Result{}, err
	}
	title := cleanTitle(in.Title)
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		if r, ok, err := byOrigin(tx, in.AgentID, in.CallID); ok || err != nil {
			return r, nil, err
		}
		var live int
		if err := tx.QueryRow(`SELECT COUNT(*) FROM projects WHERE id = ?`, in.ProjectID).Scan(&live); err != nil {
			return Result{}, nil, err
		}
		if live == 0 {
			return Result{}, nil, ErrNoProject
		}
		id, now := s.newID(), s.now().UnixMilli()
		if _, err := tx.Exec(`INSERT INTO designs (id, project_id, origin_host_id, title, content_rev, created_at, updated_at) VALUES (?, ?, ?, ?, 1, ?, ?)`,
			id, in.ProjectID, s.hostID, title, now, now); err != nil {
			return Result{}, nil, err
		}
		if err := s.addRevision(tx, id, 1, 0, Author{"agent", in.AgentID}, in.HTML, now); err != nil {
			return Result{}, nil, err
		}
		if _, err := tx.Exec(`INSERT INTO design_origins (agent_id, call_id, design_id, rev) VALUES (?, ?, ?, 1)`, in.AgentID, in.CallID, id); err != nil {
			return Result{}, nil, err
		}
		v, err := bump(tx)
		return Result{DesignID: id, ContentRev: 1, CatalogVersion: v, Changed: true}, &Event{v, id, 1}, err
	})
}

func (s *Store) addRevision(tx *sql.Tx, designID string, rev, parent int64, by Author, doc []byte, now int64) error {
	var p any
	if parent > 0 {
		p = parent
	}
	_, err := tx.Exec(`INSERT INTO design_revisions (id, design_id, rev, parent_rev, author_kind, author_ref, host_id, created_at, html) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		s.newID(), designID, rev, p, by.Kind, by.Ref, s.hostID, now, string(doc))
	return err
}

// Save appends a revision whose parent is expectedRev, which must still be the design's current one.
func (s *Store) Save(designID string, expectedRev int64, doc []byte, by Author) (Result, error) {
	if !validID(designID) || expectedRev < 1 || (by.Kind != "user" && by.Kind != "agent") || by.Ref == "" {
		return Result{}, ErrInvalid
	}
	if err := checkDocument(doc); err != nil {
		return Result{}, err
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		return s.saveRevision(tx, designID, expectedRev, doc, by)
	})
}

func (s *Store) saveRevision(tx *sql.Tx, designID string, expectedRev int64, doc []byte, by Author) (Result, *Event, error) {
	var cur int64
	if err := tx.QueryRow(`SELECT content_rev FROM designs WHERE id = ?`, designID).Scan(&cur); errors.Is(err, sql.ErrNoRows) {
		return Result{}, nil, ErrNotFound
	} else if err != nil {
		return Result{}, nil, err
	}
	if cur != expectedRev {
		return Result{}, nil, ErrConflict
	}
	now := s.now().UnixMilli()
	next := cur + 1
	if err := s.addRevision(tx, designID, next, cur, by, doc, now); err != nil {
		return Result{}, nil, err
	}
	if _, err := tx.Exec(`UPDATE designs SET content_rev = ?, updated_at = ? WHERE id = ?`, next, now, designID); err != nil {
		return Result{}, nil, err
	}
	if err := pruneBodies(tx, designID, next); err != nil {
		return Result{}, nil, err
	}
	v, err := bump(tx)
	return Result{DesignID: designID, ContentRev: next, CatalogVersion: v, Changed: true}, &Event{v, designID, next}, err
}

// pruneBodies drops the HTML of revisions older than the latest keepRevisions, except those an origin points at.
// Their rows stay.
func pruneBodies(tx *sql.Tx, designID string, latest int64) error {
	_, err := tx.Exec(`UPDATE design_revisions SET html = NULL WHERE design_id = ? AND rev <= ? AND html IS NOT NULL
		AND NOT EXISTS (SELECT 1 FROM design_origins o WHERE o.design_id = design_revisions.design_id AND o.rev = design_revisions.rev)`,
		designID, latest-keepRevisions)
	return err
}

// Get is a design and its current document.
func (s *Store) Get(designID string) (Summary, []byte, error) {
	if !validID(designID) {
		return Summary{}, nil, ErrInvalid
	}
	var d Summary
	var html sql.NullString
	err := s.db.QueryRow(`SELECT d.id, d.project_id, d.folder_id, d.title, d.content_rev, d.origin_host_id, d.created_at, d.updated_at, r.html
		FROM designs d JOIN design_revisions r ON r.design_id = d.id AND r.rev = d.content_rev WHERE d.id = ?`, designID).
		Scan(&d.ID, &d.ProjectID, &d.FolderID, &d.Title, &d.ContentRev, &d.OriginHostID, &d.CreatedAt, &d.UpdatedAt, &html)
	if errors.Is(err, sql.ErrNoRows) {
		return Summary{}, nil, ErrNotFound
	}
	if err != nil {
		return Summary{}, nil, err
	}
	return d, []byte(html.String), nil
}

// List is one page of the catalog, with every folder. A cursor from an older catalog version is a conflict.
func (s *Store) List(cursor string) (Page, error) {
	var after string
	var want int64
	if cursor != "" {
		var err error
		if want, after, err = parseCursor(cursor); err != nil {
			return Page{}, err
		}
	}
	tx, err := s.db.Begin()
	if err != nil {
		return Page{}, err
	}
	defer tx.Rollback()
	p := Page{Folders: []Folder{}, Designs: []Summary{}}
	if p.CatalogVersion, err = version(tx); err != nil {
		return Page{}, err
	}
	if cursor != "" && want != p.CatalogVersion {
		return Page{}, ErrConflict
	}
	rows, err := tx.Query(`SELECT id, name, created_at FROM design_folders ORDER BY created_at, id`)
	if err != nil {
		return Page{}, err
	}
	for rows.Next() {
		var f Folder
		if err := rows.Scan(&f.ID, &f.Name, &f.CreatedAt); err != nil {
			rows.Close()
			return Page{}, err
		}
		p.Folders = append(p.Folders, f)
	}
	if err := closeRows(rows); err != nil {
		return Page{}, err
	}
	rows, err = tx.Query(`SELECT id, project_id, folder_id, title, content_rev, origin_host_id, created_at, updated_at FROM designs WHERE id > ? ORDER BY id LIMIT ?`, after, PageSize+1)
	if err != nil {
		return Page{}, err
	}
	for rows.Next() {
		var d Summary
		if err := rows.Scan(&d.ID, &d.ProjectID, &d.FolderID, &d.Title, &d.ContentRev, &d.OriginHostID, &d.CreatedAt, &d.UpdatedAt); err != nil {
			rows.Close()
			return Page{}, err
		}
		p.Designs = append(p.Designs, d)
	}
	if err := closeRows(rows); err != nil {
		return Page{}, err
	}
	if len(p.Designs) > PageSize {
		p.Designs = p.Designs[:PageSize]
		p.Next = makeCursor(p.CatalogVersion, p.Designs[PageSize-1].ID)
	}
	return p, nil
}

func closeRows(rows *sql.Rows) error {
	err := rows.Err()
	if cerr := rows.Close(); err == nil {
		err = cerr
	}
	return err
}

func makeCursor(version int64, after string) string {
	return base64.RawURLEncoding.EncodeToString([]byte(strconv.FormatInt(version, 10) + ":" + after))
}

func parseCursor(c string) (int64, string, error) {
	raw, err := base64.RawURLEncoding.DecodeString(c)
	if err != nil {
		return 0, "", ErrInvalid
	}
	v, after, ok := strings.Cut(string(raw), ":")
	n, perr := strconv.ParseInt(v, 10, 64)
	if !ok || perr != nil || !validID(after) {
		return 0, "", ErrInvalid
	}
	return n, after, nil
}

// requireDesigns fails with ErrNotFound unless every id is a design.
func requireDesigns(tx *sql.Tx, ids []string) error {
	var n int
	if err := tx.QueryRow(`SELECT COUNT(*) FROM designs WHERE id IN (`+placeholders(len(ids))+`)`, anys(ids)...).Scan(&n); err != nil {
		return err
	}
	if n != len(ids) {
		return ErrNotFound
	}
	return nil
}

func placeholders(n int) string { return strings.TrimSuffix(strings.Repeat("?,", n), ",") }

func anys(ids []string) []any {
	out := make([]any, len(ids))
	for i, id := range ids {
		out[i] = id
	}
	return out
}

// CreateFolder makes the folder createID names and, in the same transaction, files designIDs in it. Asking again
// with the same createID and name returns the folder already made.
func (s *Store) CreateFolder(createID, name string, expectedVersion int64, designIDs []string) (Result, error) {
	name, err := cleanName(name)
	if err != nil || !validID(createID) {
		return Result{}, ErrInvalid
	}
	var ids []string
	if len(designIDs) > 0 {
		if ids, err = cleanIDs(designIDs); err != nil {
			return Result{}, err
		}
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		var had string
		switch err := tx.QueryRow(`SELECT name_key FROM design_folders WHERE id = ?`, createID).Scan(&had); {
		case err == nil:
			if had != fold(name) {
				return Result{}, nil, ErrInvalid
			}
			v, err := version(tx)
			return Result{FolderID: createID, CatalogVersion: v}, nil, err
		case !errors.Is(err, sql.ErrNoRows):
			return Result{}, nil, err
		}
		if _, err := expect(tx, expectedVersion); err != nil {
			return Result{}, nil, err
		}
		if err := requireDesigns(tx, ids); err != nil {
			return Result{}, nil, err
		}
		if _, err := tx.Exec(`INSERT INTO design_folders (id, name, name_key, created_at) VALUES (?, ?, ?, ?)`, createID, name, fold(name), s.now().UnixMilli()); err != nil {
			if isUnique(err) {
				return Result{}, nil, ErrInvalid
			}
			return Result{}, nil, err
		}
		if len(ids) > 0 {
			if _, err := tx.Exec(`UPDATE designs SET folder_id = ? WHERE id IN (`+placeholders(len(ids))+`)`, append([]any{createID}, anys(ids)...)...); err != nil {
				return Result{}, nil, err
			}
		}
		v, err := bump(tx)
		return Result{FolderID: createID, CatalogVersion: v, Changed: true}, &Event{CatalogVersion: v}, err
	})
}

func isUnique(err error) bool {
	return err != nil && strings.Contains(err.Error(), "UNIQUE constraint failed")
}

func (s *Store) RenameFolder(folderID, name string, expectedVersion int64) (Result, error) {
	name, err := cleanName(name)
	if err != nil || !validID(folderID) {
		return Result{}, ErrInvalid
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		cur, err := expect(tx, expectedVersion)
		if err != nil {
			return Result{}, nil, err
		}
		var had string
		if err := tx.QueryRow(`SELECT name FROM design_folders WHERE id = ?`, folderID).Scan(&had); errors.Is(err, sql.ErrNoRows) {
			return Result{}, nil, ErrNotFound
		} else if err != nil {
			return Result{}, nil, err
		}
		if had == name {
			return Result{FolderID: folderID, CatalogVersion: cur}, nil, nil
		}
		if _, err := tx.Exec(`UPDATE design_folders SET name = ?, name_key = ? WHERE id = ?`, name, fold(name), folderID); err != nil {
			if isUnique(err) {
				return Result{}, nil, ErrInvalid
			}
			return Result{}, nil, err
		}
		v, err := bump(tx)
		return Result{FolderID: folderID, CatalogVersion: v, Changed: true}, &Event{CatalogVersion: v}, err
	})
}

// DeleteFolder removes the folder only; every design in it becomes Unfiled.
func (s *Store) DeleteFolder(folderID string, expectedVersion int64) (Result, error) {
	if !validID(folderID) {
		return Result{}, ErrInvalid
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		if _, err := expect(tx, expectedVersion); err != nil {
			return Result{}, nil, err
		}
		if _, err := tx.Exec(`UPDATE designs SET folder_id = NULL WHERE folder_id = ?`, folderID); err != nil {
			return Result{}, nil, err
		}
		res, err := tx.Exec(`DELETE FROM design_folders WHERE id = ?`, folderID)
		if err != nil {
			return Result{}, nil, err
		}
		if n, _ := res.RowsAffected(); n == 0 {
			return Result{}, nil, ErrNotFound
		}
		v, err := bump(tx)
		return Result{CatalogVersion: v, Changed: true}, &Event{CatalogVersion: v}, err
	})
}

// Move files every design in folderID, or in none when it is nil. All move or none; designs already there stay.
func (s *Store) Move(designIDs []string, folderID *string, expectedVersion int64) (Result, error) {
	ids, err := cleanIDs(designIDs)
	if err != nil || folderID != nil && !validID(*folderID) {
		return Result{}, ErrInvalid
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		cur, err := expect(tx, expectedVersion)
		if err != nil {
			return Result{}, nil, err
		}
		var dest any
		if folderID != nil {
			var n int
			if err := tx.QueryRow(`SELECT COUNT(*) FROM design_folders WHERE id = ?`, *folderID).Scan(&n); err != nil {
				return Result{}, nil, err
			}
			if n == 0 {
				return Result{}, nil, ErrNotFound
			}
			dest = *folderID
		}
		if err := requireDesigns(tx, ids); err != nil {
			return Result{}, nil, err
		}
		res, err := tx.Exec(`UPDATE designs SET folder_id = ? WHERE folder_id IS NOT ? AND id IN (`+placeholders(len(ids))+`)`, append([]any{dest, dest}, anys(ids)...)...)
		if err != nil {
			return Result{}, nil, err
		}
		if n, _ := res.RowsAffected(); n == 0 {
			return Result{CatalogVersion: cur}, nil, nil
		}
		v, err := bump(tx)
		return Result{CatalogVersion: v, Changed: true}, &Event{CatalogVersion: v}, err
	})
}

// Reload announces a catalog version the store didn't write: a project's removal sets its designs' project to none
// in the registry's transaction.
func (s *Store) Reload() error {
	v, err := version(s.db)
	if err != nil {
		return err
	}
	s.mu.Lock()
	moved := v != s.seen
	s.mu.Unlock()
	if moved {
		s.publish(Event{CatalogVersion: v})
	}
	return nil
}
