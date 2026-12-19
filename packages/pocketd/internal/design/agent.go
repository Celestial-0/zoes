package design

import (
	"database/sql"
	"errors"
)

var (
	// ErrForbidden: the design isn't in the caller's project, or its project or host is gone.
	ErrForbidden = errors.New("That design isn't in this chat's project")
	// ErrNotBound: nothing is bound to the chat.
	ErrNotBound = errors.New("No design is bound to this chat; the user picks one in Zoes Design")
	// ErrAmbiguous: the chat saved several pages as designs and the user hasn't picked one.
	ErrAmbiguous = errors.New("This chat saved several designs; the user picks one in Zoes Design")
	// ErrAlreadyBound: the chat has a design, so it updates that one.
	ErrAlreadyBound = errors.New("This chat already has a design; save with its expectedContentRev to update it")
)

// Access is who an agent is: its chat, and the project that chat's folder belongs to, as the daemon resolved it.
// Everything an agent may touch is the one design bound to the chat, inside that project.
type Access struct {
	AgentID   string
	ProjectID string
}

func (a Access) valid() bool { return a.AgentID != "" && a.ProjectID != "" }

// bound is the design a chat may use: the owner's binding, else the one design its saved pages are, else none.
func bound(tx *sql.Tx, a Access) (string, error) {
	var id string
	switch err := tx.QueryRow(`SELECT design_id FROM design_bindings WHERE agent_id = ?`, a.AgentID).Scan(&id); {
	case err == nil:
		return id, nil
	case !errors.Is(err, sql.ErrNoRows):
		return "", err
	}
	rows, err := tx.Query(`SELECT DISTINCT design_id FROM design_origins WHERE agent_id = ? LIMIT 2`, a.AgentID)
	if err != nil {
		return "", err
	}
	var ids []string
	for rows.Next() {
		var d string
		if err := rows.Scan(&d); err != nil {
			rows.Close()
			return "", err
		}
		ids = append(ids, d)
	}
	if err := closeRows(rows); err != nil {
		return "", err
	}
	switch len(ids) {
	case 0:
		return "", ErrNotBound
	case 1:
		return ids[0], nil
	}
	return "", ErrAmbiguous
}

// inProject fails with ErrForbidden unless the design is in the caller's project, which still exists, on this host.
func (s *Store) inProject(tx *sql.Tx, designID string, a Access) error {
	var project sql.NullString
	var host string
	err := tx.QueryRow(`SELECT project_id, origin_host_id FROM designs WHERE id = ?`, designID).Scan(&project, &host)
	if errors.Is(err, sql.ErrNoRows) {
		return ErrNotFound
	}
	if err != nil {
		return err
	}
	if !project.Valid || project.String != a.ProjectID || host != s.hostID {
		return ErrForbidden
	}
	return nil
}

// resolve is the design the chat is bound to, checked against its project.
func (s *Store) resolve(tx *sql.Tx, a Access) (string, error) {
	if !a.valid() {
		return "", ErrInvalid
	}
	id, err := bound(tx, a)
	if err != nil {
		return "", err
	}
	return id, s.inProject(tx, id, a)
}

// Bind makes designID the one design the chat may use. It replaces an earlier binding and changes no catalog data.
func (s *Store) Bind(a Access, designID string) (Result, error) {
	if !a.valid() || !validID(designID) {
		return Result{}, ErrInvalid
	}
	s.commit.Lock()
	defer s.commit.Unlock()
	tx, err := s.db.Begin()
	if err != nil {
		return Result{}, err
	}
	defer tx.Rollback()
	if err := s.inProject(tx, designID, a); err != nil {
		return Result{}, err
	}
	if _, err := tx.Exec(`INSERT INTO design_bindings (agent_id, design_id) VALUES (?, ?) ON CONFLICT (agent_id) DO UPDATE SET design_id = excluded.design_id`, a.AgentID, designID); err != nil {
		return Result{}, err
	}
	r := Result{DesignID: designID}
	if err := tx.QueryRow(`SELECT content_rev FROM designs WHERE id = ?`, designID).Scan(&r.ContentRev); err != nil {
		return Result{}, err
	}
	return r, tx.Commit()
}

// AgentDesign is the design bound to the chat, without its document.
func (s *Store) AgentDesign(a Access) (Summary, error) {
	d, _, err := s.agentGet(a, false)
	return d, err
}

// AgentGet is the design bound to the chat and its current document.
func (s *Store) AgentGet(a Access) (Summary, []byte, error) { return s.agentGet(a, true) }

func (s *Store) agentGet(a Access, withBody bool) (Summary, []byte, error) {
	tx, err := s.db.Begin()
	if err != nil {
		return Summary{}, nil, err
	}
	defer tx.Rollback()
	id, err := s.resolve(tx, a)
	if err != nil {
		return Summary{}, nil, err
	}
	var d Summary
	var html sql.NullString
	query := `SELECT d.id, d.project_id, d.folder_id, d.title, d.content_rev, d.origin_host_id, d.created_at, d.updated_at, ` + map[bool]string{true: `r.html`, false: `NULL`}[withBody] +
		` FROM designs d JOIN design_revisions r ON r.design_id = d.id AND r.rev = d.content_rev WHERE d.id = ?`
	err = tx.QueryRow(query, id).Scan(&d.ID, &d.ProjectID, &d.FolderID, &d.Title, &d.ContentRev, &d.OriginHostID, &d.CreatedAt, &d.UpdatedAt, &html)
	if err != nil {
		return Summary{}, nil, err
	}
	return d, []byte(html.String), nil
}

// AgentSave appends a revision, written by the agent, to the design bound to the chat. expectedRev must still be its
// current revision.
func (s *Store) AgentSave(a Access, expectedRev int64, doc []byte) (Result, error) {
	if !a.valid() || expectedRev < 1 {
		return Result{}, ErrInvalid
	}
	if err := checkDocument(doc); err != nil {
		return Result{}, err
	}
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		id, err := s.resolve(tx, a)
		if err != nil {
			return Result{}, nil, err
		}
		return s.saveRevision(tx, id, expectedRev, doc, Author{"agent", a.AgentID})
	})
}

// AgentCreate saves a page as a new design in the caller's project and binds the chat to it. A chat that has a
// design updates it instead, so a retried create can't make a second one.
func (s *Store) AgentCreate(a Access, title string, doc []byte) (Result, error) {
	if !a.valid() {
		return Result{}, ErrInvalid
	}
	if err := checkDocument(doc); err != nil {
		return Result{}, err
	}
	title = cleanTitle(title)
	return s.write(func(tx *sql.Tx) (Result, *Event, error) {
		switch _, err := bound(tx, a); {
		case err == nil, errors.Is(err, ErrAmbiguous):
			return Result{}, nil, ErrAlreadyBound
		case !errors.Is(err, ErrNotBound):
			return Result{}, nil, err
		}
		var live int
		if err := tx.QueryRow(`SELECT COUNT(*) FROM projects WHERE id = ?`, a.ProjectID).Scan(&live); err != nil {
			return Result{}, nil, err
		}
		if live == 0 {
			return Result{}, nil, ErrNoProject
		}
		id, now := s.newID(), s.now().UnixMilli()
		if _, err := tx.Exec(`INSERT INTO designs (id, project_id, origin_host_id, title, content_rev, created_at, updated_at) VALUES (?, ?, ?, ?, 1, ?, ?)`,
			id, a.ProjectID, s.hostID, title, now, now); err != nil {
			return Result{}, nil, err
		}
		if err := s.addRevision(tx, id, 1, 0, Author{"agent", a.AgentID}, doc, now); err != nil {
			return Result{}, nil, err
		}
		if _, err := tx.Exec(`INSERT INTO design_bindings (agent_id, design_id) VALUES (?, ?)`, a.AgentID, id); err != nil {
			return Result{}, nil, err
		}
		v, err := bump(tx)
		return Result{DesignID: id, ContentRev: 1, CatalogVersion: v, Changed: true}, &Event{v, id, 1}, err
	})
}
