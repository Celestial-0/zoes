package botstore

import (
	"bytes"
	"cmp"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
)

// Template is a packaged group: its members and the group's GitHub identity. A group
// made from it keeps its id as provenance only.
type Template struct {
	ID, Name    string
	Description string // what it does, for the gallery; optional
	Identity    string // group default: "app" or "owner"
	Members     []TemplateMember
}

// TemplateMember is one bot of a template, by its key ("pm", "tech-lead").
type TemplateMember struct {
	Key, Name, Model, Effort, Access string
	Tools, DisallowedTools           []string
	Soul                             []byte
	Skills                           map[string][]byte // path under skills/ -> content
	Connectors                       []string          // MCP servers it wants, by name; the owner attaches them
	Automations                      []TemplateAutomation
}

// TemplateAutomation is a scheduled job a member brings. A group made from the template gets it paused: nobody
// has turned it on, so nobody approves its runs yet. It holds no secret, token, bound session or approver.
type TemplateAutomation struct {
	Name        string          `json:"name"`
	Prompt      string          `json:"prompt"`
	Provider    string          `json:"provider"`
	Schedule    json.RawMessage `json:"schedule"` // a proto.Schedule
	Access      string          `json:"access,omitempty"`
	Model       string          `json:"model,omitempty"`
	Effort      string          `json:"effort,omitempty"`
	NewWorktree bool            `json:"newWorktree,omitempty"`
	Webhook     bool            `json:"webhook,omitempty"`
}

// Without is t less the members whose keys omit names: what the owner kept in group.create. A key t has no member
// for, or every member at once, can't be left out. t itself is not
// changed.
func (t Template) Without(omit []string) (Template, error) {
	for _, key := range omit {
		if !slices.ContainsFunc(t.Members, func(m TemplateMember) bool { return m.Key == key }) {
			return Template{}, fmt.Errorf("%s has no member %q", t.Name, key)
		}
	}
	kept := slices.DeleteFunc(slices.Clone(t.Members), func(m TemplateMember) bool { return slices.Contains(omit, m.Key) })
	if len(kept) == 0 {
		return Template{}, fmt.Errorf("leaving out every member of %s leaves no group", t.Name)
	}
	t.Members = kept
	return t, nil
}

// CreateFromTemplate makes group groupID ("" picks an id) from t, in project projectID ("" none): one bot
// per member, named the member's name or the first free "Name 2", every folder seeded.
func (s *Store) CreateFromTemplate(t Template, groupID, projectID string, now int64) (Group, []Bot, error) {
	var g Group
	var made []Bot
	err := s.change(func() error {
		var err error
		g, err = prepareGroup(s.db, Group{ID: groupID, Name: t.Name, Project: projectID, Template: t.ID, GitHubIdentity: t.Identity}, now)
		if err != nil {
			return err
		}
		if err := seedGroup(s.state, g, []byte(groupNotes)); err != nil {
			return err
		}
		made, err = s.populate(&g, t, now)
		return err
	})
	if err != nil {
		return Group{}, nil, err
	}
	return g, made, nil
}

// populate makes t's bots in group g, still in their first-run setup, seeds their folders, and in one transaction
// writes g, them and their membership. On failure the new bots' folders are removed.
func (s *Store) populate(g *Group, t Template, now int64) ([]Bot, error) {
	var made []Bot
	var taken, ids []string
	for _, m := range t.Members {
		name, err := uniqueName(s.db, m.Name, taken)
		if err != nil {
			return nil, err
		}
		b, err := prepareBot(Bot{Name: name, Project: g.Project, Template: t.ID, TemplateKey: m.Key, Model: m.Model, Effort: m.Effort,
			Access: m.Access, Tools: slices.Clone(m.Tools), DisallowedTools: slices.Clone(m.DisallowedTools), FirstRun: true}, now)
		if err != nil {
			return nil, fmt.Errorf("template %s, member %s: %w", t.ID, m.Key, err)
		}
		taken, ids, made = append(taken, name), append(ids, b.ID), append(made, b)
	}
	undo := func() {
		for _, b := range made {
			os.RemoveAll(BotDir(s.state, b.ID))
		}
	}
	for i, m := range t.Members {
		if err := seedBot(s.state, made[i].ID, m.Soul, m.Skills); err != nil {
			undo()
			return nil, err
		}
	}
	err := s.inTx(func(tx *sql.Tx) error {
		if err := insertGroup(tx, g); err != nil {
			return err
		}
		for i := range made {
			if err := insertBot(tx, &made[i]); err != nil {
				return err
			}
			if err := approveSeeded(tx, made[i].ID, t.Members[i].Skills, now); err != nil {
				return err
			}
		}
		return addMembers(tx, g.ID, ids)
	})
	if err != nil {
		undo()
		return nil, err
	}
	return made, nil
}

// memberKeyPattern is a template member key, as bots.templateKey: one path segment, safe as a folder name.
var memberKeyPattern = regexp.MustCompile(`^[a-z0-9][a-z0-9-]{0,31}$`)

// notKey is what a name loses on its way to a key.
var notKey = regexp.MustCompile(`[^a-z0-9]+`)

// memberKey is b's key in a template: its own template key when that is free, else its name made a key
// ("SEO watcher" -> "seo-watcher"), counted up past taken ("seo-watcher-2").
func memberKey(b Bot, taken []string) string {
	base := b.TemplateKey
	if !memberKeyPattern.MatchString(base) {
		base = strings.Trim(notKey.ReplaceAllString(strings.ToLower(b.Name), "-"), "-")
		if len(base) > 28 { // room for "-99"
			base = strings.TrimRight(base[:28], "-")
		}
		base = cmp.Or(base, "bot")
	}
	key := base
	for n := 2; slices.Contains(taken, key); n++ {
		key = fmt.Sprintf("%s-%d", base, n)
	}
	return key
}

// TemplateOf is what saving group id as a template keeps (decision 21): per member, in order, a key, its name,
// model, effort, access, tools, SOUL.md, approved skills (the bytes approved, unchanged since) and connector names;
// the group's identity default; the group's name. It never reads MEMORY.md, memory/, NOTES.md,
// drafts, connector configs or secrets, nor any session. ids are the members' bot ids, in t.Members' order. The
// template has no id, description or automations yet (the caller adds them).
func (s *Store) TemplateOf(id string) (t Template, ids []string, err error) {
	g, err := s.Group(id)
	if err != nil {
		return Template{}, nil, err
	}
	ms, err := s.Members(id)
	if err != nil {
		return Template{}, nil, err
	}
	if len(ms) == 0 {
		return Template{}, nil, fmt.Errorf("%s has no bots to save", g.Name)
	}
	t = Template{Name: g.Name, Identity: g.GitHubIdentity}
	var taken []string
	for _, b := range ms {
		key := memberKey(b, taken)
		taken = append(taken, key)
		soul, err := readPlain(BotDir(s.state, b.ID), "SOUL.md")
		if err != nil {
			return Template{}, nil, fmt.Errorf("reading %s's SOUL.md: %w", b.Name, err)
		}
		if len(bytes.TrimSpace(soul)) == 0 {
			return Template{}, nil, fmt.Errorf("%s's SOUL.md is empty: say who it is before saving the group", b.Name)
		}
		approved, err := s.ApprovedSkills(b.ID)
		if err != nil {
			return Template{}, nil, err
		}
		skills := make(map[string][]byte, len(approved))
		for name, body := range approved {
			skills[name+"/SKILL.md"] = body
		}
		connectors, err := connectorNamesOf(s.db, b.ID)
		if err != nil {
			return Template{}, nil, err
		}
		t.Members = append(t.Members, TemplateMember{Key: key, Name: b.Name, Model: b.Model, Effort: b.Effort, Access: b.Access,
			Tools: slices.Clone(b.Tools), DisallowedTools: slices.Clone(b.DisallowedTools), Soul: soul, Skills: skills,
			Connectors: connectors})
		ids = append(ids, b.ID)
	}
	return t, ids, nil
}

// connectorNamesOf are bot's connectors by name, in order. Their configs are never read.
func connectorNamesOf(q querier, bot string) ([]string, error) {
	rows, err := q.Query(`SELECT name FROM bot_connectors WHERE bot_id = ? ORDER BY position`, bot)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var names []string
	for rows.Next() {
		var n string
		if err := rows.Scan(&n); err != nil {
			return nil, err
		}
		names = append(names, n)
	}
	return names, rows.Err()
}

// TemplateRow is a template an owner saved, as the templates index lists it.
type TemplateRow struct {
	ID, Name  string
	Path      string // relative to state/, slash-separated
	CreatedAt int64
}

// SaveTemplate saves a template called name and returns its new id: write makes its folder at dir
// (state/templates/<id>, not there yet), then the index gets its row. A row that can't be added takes the folder
// away; a folder with no row is never listed.
func (s *Store) SaveTemplate(name string, now int64, write func(dir string) error) (string, error) {
	name = strings.TrimSpace(name)
	if name == "" {
		return "", errors.New("a template needs a name")
	}
	id := NewID("tpl_", 10)
	rel := "templates/" + id
	dir := filepath.Join(s.state, filepath.FromSlash(rel))
	err := s.change(func() error {
		if err := write(dir); err != nil {
			return err
		}
		if _, err := s.db.Exec(`INSERT INTO templates (id, source, path, name, created_at) VALUES (?, 'user', ?, ?, ?)`, id, rel, name, now); err != nil {
			os.RemoveAll(dir)
			return err
		}
		return nil
	})
	if err != nil {
		return "", err
	}
	return id, nil
}

// UserTemplates are the templates the owner saved, oldest first.
func (s *Store) UserTemplates() ([]TemplateRow, error) {
	rows, err := s.db.Query(`SELECT id, name, path, created_at FROM templates WHERE source = 'user' ORDER BY created_at, id`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []TemplateRow
	for rows.Next() {
		var r TemplateRow
		if err := rows.Scan(&r.ID, &r.Name, &r.Path, &r.CreatedAt); err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}

// TemplateDir is the folder of the template the owner saved as id; ErrUnknown when none is (a built-in has no row).
func (s *Store) TemplateDir(id string) (string, error) {
	var rel string
	err := s.db.QueryRow(`SELECT path FROM templates WHERE id = ? AND source = 'user'`, id).Scan(&rel)
	if errors.Is(err, sql.ErrNoRows) {
		return "", ErrUnknown
	}
	if err != nil {
		return "", err
	}
	return filepath.Join(s.state, filepath.FromSlash(rel)), nil
}

// DeleteTemplate moves the saved template id's folder to the trash, then drops its row. Groups made from it keep
// its id as provenance. ErrUnknown when the owner saved no template id; a built-in can't be deleted.
func (s *Store) DeleteTemplate(id string) error {
	return s.change(func() error {
		dir, err := s.TemplateDir(id)
		if err != nil {
			return err
		}
		if err := s.trashDir(dir); err != nil {
			return err
		}
		_, err = s.db.Exec(`DELETE FROM templates WHERE id = ?`, id)
		return err
	})
}
