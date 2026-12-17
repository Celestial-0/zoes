package orch

import (
	"database/sql"
	"encoding/json"
	"errors"
	"path"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"
	"unicode"

	"pocketd/internal/proto"
)

const libraryPin = "pin"

var link = regexp.MustCompile("https?://")

// linksIn is each link text holds, once, without the brackets around it and the punctuation that follows it in prose or
// Markdown.
func linksIn(text string) []string {
	var out []string
	seen := map[string]bool{}
	for {
		at := link.FindStringIndex(text)
		if at == nil {
			return out
		}
		text = text[at[0]:]
		l := text[:linkEnd(text)]
		text = text[len(l):]
		l = strings.TrimRight(l, ".,;:!?'*_")
		if _, rest, _ := strings.Cut(l, "://"); rest != "" && !seen[l] {
			seen[l] = true
			out = append(out, l)
		}
	}
}

// linkEnd is where the link text starts with ends: at what no link holds, or at a bracket closing one opened before it.
func linkEnd(text string) int {
	round, square := 0, 0
	for i, r := range text {
		switch r {
		case '(':
			round++
		case ')':
			round--
		case '[':
			square++
		case ']':
			square--
		}
		if round < 0 || square < 0 || unicode.IsSpace(r) || strings.ContainsRune("<>\"`|", r) {
			return i
		}
	}
	return len(text)
}

// FileKind is how a file named name shows: an image, or any other file.
func FileKind(name string) string {
	if slices.Contains([]string{".png", ".jpg", ".jpeg", ".gif", ".webp", ".heic"}, strings.ToLower(path.Ext(name))) {
		return proto.FileImage
	}
	return proto.FileOther
}

func libraryOf(it proto.Item) []proto.LibraryEntry {
	if it.ParentToolUseID != "" {
		return nil
	}
	var out []proto.LibraryEntry
	switch {
	case it.Kind == "file" && it.File != nil:
		out = append(out, proto.LibraryEntry{Kind: FileKind(it.File.Name), Title: it.File.Name, FileID: it.File.FileID})
	case it.Kind == "assistant", it.Kind == "user" && it.Origin == "":
		for _, f := range it.Files {
			out = append(out, proto.LibraryEntry{Kind: f.Kind, Title: f.Name, FileID: f.FileID})
		}
		for _, l := range linksIn(it.Text) {
			_, title, _ := strings.Cut(l, "://")
			out = append(out, proto.LibraryEntry{Kind: "link", Title: strings.TrimSuffix(title, "/"), URL: l})
		}
	}
	return out
}

// putLibrary has the Library hold what it puts there now, and its pin. An entry that was there keeps its id, which a page
// may go on from while the item streams.
func putLibrary(tx *Tx, session string, it proto.Item) error {
	rows, err := tx.Query(`SELECT id, kind, title, url, file_id FROM bot_library WHERE session_id = ? AND item_id = ? AND kind != ?`, session, it.ID, libraryPin)
	if err != nil {
		return err
	}
	had := map[proto.LibraryEntry]int64{}
	for rows.Next() {
		var id int64
		var e proto.LibraryEntry
		if err := rows.Scan(&id, &e.Kind, &e.Title, &e.URL, &e.FileID); err != nil {
			rows.Close()
			return err
		}
		had[e] = id
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	for _, e := range libraryOf(it) {
		if _, ok := had[e]; ok {
			delete(had, e)
			continue
		}
		if _, err := tx.Exec(`INSERT INTO bot_library (session_id, item_id, kind, title, url, file_id, at) VALUES (?, ?, ?, ?, ?, ?, ?)`, session, it.ID, e.Kind, e.Title, e.URL, e.FileID, it.Ts); err != nil {
			return err
		}
	}
	for _, id := range had {
		if _, err := tx.Exec(`DELETE FROM bot_library WHERE id = ?`, id); err != nil {
			return err
		}
	}
	return nil
}

// FillLibrary puts in the Library what the Home chats it doesn't follow yet hold already.
func (s *Store) FillLibrary() error {
	rows, err := s.db.Query(`SELECT id FROM sessions WHERE bot_id != '' AND library = 0`)
	if err != nil {
		return err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return err
		}
		ids = append(ids, id)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	for _, id := range ids {
		if err := s.Tx(func(tx *Tx) error { return fillLibrary(tx, id) }); err != nil {
			return err
		}
	}
	return nil
}

func fillLibrary(tx *Tx, session string) error {
	var filled bool
	if err := tx.QueryRow(`SELECT library FROM sessions WHERE id = ?`, session).Scan(&filled); err != nil || filled {
		return err
	}
	rows, err := tx.Query(`SELECT body FROM items WHERE session_id = ? AND parent_tool = '' AND kind IN ('user', 'assistant', 'file') ORDER BY seq`, session)
	if err != nil {
		return err
	}
	var items []proto.Item
	for rows.Next() {
		var body []byte
		var it proto.Item
		if err := rows.Scan(&body); err != nil {
			rows.Close()
			return err
		}
		if json.Unmarshal(body, &it) == nil {
			items = append(items, it)
		}
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	for _, it := range items {
		if err := putLibrary(tx, session, it); err != nil {
			return err
		}
	}
	_, err = tx.Exec(`UPDATE sessions SET library = 1 WHERE id = ?`, session)
	return err
}

func (s *Store) PinItem(session string, it proto.Item, pinned bool) error {
	return s.Tx(func(tx *Tx) error {
		if _, err := tx.Exec(`DELETE FROM bot_library WHERE session_id = ? AND item_id = ? AND kind = ?`, session, it.ID, libraryPin); err != nil || !pinned {
			return err
		}
		_, err := tx.Exec(`INSERT INTO bot_library (session_id, item_id, kind, title, at) VALUES (?, ?, ?, ?, ?)`, session, it.ID, libraryPin, Snippet(it), it.Ts)
		return err
	})
}

// Snippet is it in one short line: its first line with words, or its file's name.
func Snippet(it proto.Item) string {
	text := it.Text
	switch {
	case it.File != nil:
		text = it.File.Name
	case strings.TrimSpace(text) == "" && len(it.Files) > 0:
		text = it.Files[0].Name
	}
	for l := range strings.Lines(text) {
		if l = strings.Join(strings.Fields(l), " "); l != "" {
			if r := []rune(l); len(r) > 120 {
				l = string(r[:119]) + "…"
			}
			return l
		}
	}
	return ""
}

// LibraryQuery asks for a page of a bot's Library. Filter is a proto.Library* filter, Query text its titles and links
// hold, After the last entry of the page before (0 for the first page).
type LibraryQuery struct {
	Bot, Filter, Query string
	Oldest             bool
	After              int64
	Limit              int
}

// Library is the page q asks for, and whether more follows it.
func (s *Store) Library(q LibraryQuery) ([]proto.LibraryEntry, bool, error) {
	query := `SELECT l.id, l.kind, l.title, l.url, l.file_id, l.at, l.session_id, l.item_id FROM sessions s JOIN bot_library l ON l.session_id = s.id WHERE s.bot_id = ?`
	args := []any{q.Bot}
	if kind := map[string]string{proto.LibraryImages: proto.FileImage, proto.LibraryLinks: "link", proto.LibraryFiles: proto.FileOther}[q.Filter]; kind != "" {
		query += ` AND l.kind = ?`
		args = append(args, kind)
	}
	if text := strings.TrimSpace(q.Query); text != "" {
		like := "%" + strings.NewReplacer(`\`, `\\`, `%`, `\%`, `_`, `\_`).Replace(text) + "%"
		query += ` AND (l.title LIKE ? ESCAPE '\' OR l.url LIKE ? ESCAPE '\')`
		args = append(args, like, like)
	}
	past, order := "<", "DESC"
	if q.Oldest {
		past, order = ">", "ASC"
	}
	if q.After > 0 {
		var at int64
		if err := s.db.QueryRow(`SELECT at FROM bot_library WHERE id = ?`, q.After).Scan(&at); errors.Is(err, sql.ErrNoRows) {
			return nil, false, refuse(CodeNotFound, "The Library changed; load it again")
		} else if err != nil {
			return nil, false, err
		}
		query += ` AND (l.at, l.id) ` + past + ` (?, ?)`
		args = append(args, at, q.After)
	}
	rows, err := s.db.Query(query+` ORDER BY l.at `+order+`, l.id `+order+` LIMIT ?`, append(args, q.Limit+1)...)
	if err != nil {
		return nil, false, err
	}
	defer rows.Close()
	var out []proto.LibraryEntry
	for rows.Next() {
		var e proto.LibraryEntry
		if err := rows.Scan(&e.ID, &e.Kind, &e.Title, &e.URL, &e.FileID, &e.At, &e.AgentID, &e.ItemID); err != nil {
			return nil, false, err
		}
		out = append(out, e)
	}
	more := len(out) > q.Limit
	return out[:min(len(out), q.Limit)], more, rows.Err()
}

// HomeBot is the bot whose Home chat session is, "" for any other session.
func (s *Store) HomeBot(session string) string {
	var bot string
	s.db.QueryRow(`SELECT bot_id FROM sessions WHERE id = ?`, session).Scan(&bot)
	return bot
}

func mergeKey(pr proto.PRRef) string {
	return "merged:" + pr.Repo + "#" + strconv.Itoa(pr.Number)
}

func (s *Store) MergedPR(parent string, pr proto.PRRef) bool {
	var found int
	return s.db.QueryRow(`SELECT 1 FROM bot_library WHERE session_id=? AND item_id=?`, parent, mergeKey(pr)).Scan(&found) == nil
}

func (s *Store) SaveMerge(task string, pr proto.ProofPR) error {
	_, err := s.db.Exec(`INSERT INTO bot_library(session_id,item_id,kind,title,url,at)
 SELECT parent_id,?1,'link',?2,?3,?4 FROM delegations WHERE task_id=?5 AND NOT EXISTS
 (SELECT 1 FROM bot_library WHERE session_id=parent_id AND item_id=?1)`,
		mergeKey(pr.PRRef), "Merged "+pr.Repo+"#"+strconv.Itoa(pr.Number)+" · "+pr.Title, pr.URL, time.Now().UnixMilli(), task)
	return err
}
