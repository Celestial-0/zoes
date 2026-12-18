// Package botstore keeps the bots, the groups they are in and the records of their runs in pocketd.db, and
// each bot's and group's folder under pocketd's state folder. It imports only the standard library.
package botstore

import (
	"cmp"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
)

const (
	// Owner is the person every client of this host is, today. A column naming a person holds it, so a
	// shared host later needs no migration.
	Owner = "owner"

	KindChat, KindDelegated, KindWorker, KindAutomation = "chat", "delegated", "worker", "automation"
	IdentityApp, IdentityOwner                          = "app", "owner"
	// MaxChainDepth is how many hops a bot chain may go below its root; plain sessions keep orch.Limits.Depth.
	MaxChainDepth = 5

	CodeNotAMember   = "not_a_member"
	CodeChainTooDeep = "chain_too_deep"
	CodeChainLoop    = "chain_loop"
)

var (
	ErrUnknown   = errors.New("no such bot, group or run")
	ErrNameTaken = errors.New("a bot already has that name")
	ErrNotMember = errors.New("not a member of a group you share")
)

// Bot is a row of bots: who a bot is and how its runs start.
type Bot struct {
	ID, Name, Host, Project, Template, TemplateKey string   // Project: project id, "" none
	Model                                          string   // "" = host default (NULL in the DB)
	Agent                                          string   // the harness it runs on; "" = claude
	Workers                                        []string // the harnesses its workers may run on; nil = its own
	Effort                                         string
	Tools                                          []string // nil = all built-in tools
	DisallowedTools                                []string
	Access                                         string // ask | edits | auto | full
	GitHubIdentity                                 string // "" = inherit, "app", "owner"
	Askers                                         []string
	Avatar                                         string
	Paused, FirstRun                               bool
	Kickoff, KickoffError                          string // a Kickoff* value and why it failed; "" for none
	Terminal                                       string // home chat
	LookAround, TidyUp                             string
	CodeWork                                       string // where a ticket it files lands: never | todo | queued
	OpenAtOnce                                     int    // the most open tickets it may have filed
	QuietTicketChanges                             []string
	// TicketOnlyFound keeps a ticket wake that found nothing out of the Home chat: its run ends quiet.
	TicketOnlyFound bool
	Tickets         bool // the owner lets it file tickets
	// BotWakes are the bots whose hand-offs it takes, one rule per sender.
	BotWakes []BotWake
	// RunsOn is the linked host it runs on, "" for this computer; RemoteHome its Home chat there, a tagged session
	// id. Host, set on a copy a host keeps of another computer's bot, is that computer: such a copy is no bot of its own.
	RunsOn, RemoteHome string
	// Projects are the project ids it works in, in order; Project is the first, "" for none.
	Projects []string
	// PinnedAt is when the owner pinned it to the top, unix ms; 0 for not pinned.
	PinnedAt int64
	// NewWork is how its new work starts: NewWorkNow or NewWorkAsk.
	NewWork string
	// KeepTo are the folders it keeps to, globs relative to the project; nil for anywhere. They flag, never block.
	KeepTo []string
	// Allow are the commands it runs without asking, in the order they were added.
	Allow []string
	// Brief is what the bot that made it said to start with; its kickoff turn carries it.
	Brief string
	// Reviews lets pocketd read the bot's work for failures worth a next step, shown as suggestions.
	Reviews   bool
	CreatedAt int64
	Position  int
}

// How a bot's new work starts: right away, or after asking its owner.
const (
	NewWorkNow = "now"
	NewWorkAsk = "ask"
)

// The code work settings: a bot that never files tickets, or files them into To do or Queued.
const (
	CodeNever  = "never"
	CodeTodo   = "todo"
	CodeQueued = "queued"
)

// DefaultOpenAtOnce is the open tickets a bot may have filed until its owner says otherwise.
const DefaultOpenAtOnce = 3

const (
	WakeMerged = "merged"
	WakeFailed = "failed"
	WakeClosed = "closed"
)

// TicketWakeKinds are the ticket changes a bot can be woken by.
var TicketWakeKinds = []string{WakeMerged, WakeFailed, WakeClosed}

// Group is a row of bot_groups: an optional container of bots, with a shared folder, a GitHub identity and the
// template it came from. It decides nothing about who hands work to whom.
type Group struct {
	ID, Name, Project, Template, GitHubIdentity string
	Folder                                      string // relative to state/
	CreatedAt                                   int64
	Position                                    int
}

// Member is a row of group_members.
type Member struct {
	Group, Bot string
	Position   int
}

// Store is the bots, groups and runs in pocketd.db. Writers serialise on mu; subscribers hear of each
// committed change after mu is released, so one may read the store back (never write it).
type Store struct {
	db    *sql.DB
	state string
	trash func(path string) error
	ro    bool

	// Homed hears of each Home chat as its run is bound to a session, and Dropped of each bot deleted; set both
	// before the store is shared.
	Homed   func(bot, agent string)
	Dropped func(bot string)

	mu sync.Mutex

	subMu sync.Mutex
	subs  map[int]func()
	next  int
}

var errReadOnly = errors.New("botstore: opened read-only")

// Open is the store in db, with bot and group folders under state (<home>/state); trash takes a deleted
// one's folder where the user can still get it back.
func Open(db *sql.DB, state string, trash func(path string) error) *Store {
	return &Store{db: db, state: state, trash: trash, subs: map[int]func(){}}
}

// OpenReadOnly is the store for lookups only, as the guard reads it: every write is refused.
func OpenReadOnly(db *sql.DB, state string) *Store {
	return &Store{db: db, state: state, ro: true, subs: map[int]func(){}}
}

// Subscribe calls fn after each committed change, until cancel.
func (s *Store) Subscribe(fn func()) (cancel func()) {
	s.subMu.Lock()
	defer s.subMu.Unlock()
	id := s.next
	s.next++
	s.subs[id] = fn
	return func() {
		s.subMu.Lock()
		delete(s.subs, id)
		s.subMu.Unlock()
	}
}

func (s *Store) notify() {
	s.subMu.Lock()
	fns := make([]func(), 0, len(s.subs))
	for _, fn := range s.subs {
		fns = append(fns, fn)
	}
	s.subMu.Unlock()
	for _, fn := range fns {
		fn()
	}
}

// change runs fn under mu and, when it succeeded, tells subscribers once mu is released.
func (s *Store) change(fn func() error) error {
	if s.ro {
		return errReadOnly
	}
	s.mu.Lock()
	err := fn()
	s.mu.Unlock()
	if err == nil {
		s.notify()
	}
	return err
}

// inTx runs fn in one transaction. The database has one connection: fn reads and writes through tx only.
func (s *Store) inTx(fn func(tx *sql.Tx) error) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if err := fn(tx); err != nil {
		return err
	}
	return tx.Commit()
}

// trashDir moves path to the trash; a path that isn't there is already gone.
func (s *Store) trashDir(path string) error {
	if err := s.trash(path); err != nil && !errors.Is(err, fs.ErrNotExist) {
		return fmt.Errorf("moving the folder %s to the Trash: %w", filepath.Base(path), err)
	}
	return nil
}

// TrashClaudeSettings moves dir's .claude entry, if it has one, to the trash and says whether it did. Claude Code
// loads the skills, commands, agents, hooks and settings in the .claude folder of every --add-dir folder, so a bot
// or group folder never reaches a run with one: a bot's skills come only from those its owner approved.
func (s *Store) TrashClaudeSettings(dir string) (bool, error) {
	path := filepath.Join(dir, ".claude")
	if _, err := os.Lstat(path); errors.Is(err, fs.ErrNotExist) {
		return false, nil
	} else if err != nil {
		return false, err
	}
	if err := s.trashDir(path); err != nil {
		return false, err
	}
	return true, nil
}

type querier interface {
	Query(query string, args ...any) (*sql.Rows, error)
	QueryRow(query string, args ...any) *sql.Row
	Exec(query string, args ...any) (sql.Result, error)
}

type scanner interface{ Scan(dest ...any) error }

// null stores "" as NULL.
func null(s string) any {
	if s == "" {
		return nil
	}
	return s
}

// jsonList is l as a JSON list; nil is [].
func jsonList(l []string) string {
	if l == nil {
		l = []string{}
	}
	b, _ := json.Marshal(l)
	return string(b)
}

// nullList stores a nil list (every tool) as NULL and any other, even empty, as JSON.
func nullList(l []string) any {
	if l == nil {
		return nil
	}
	return jsonList(l)
}

// readList is a JSON list column; an empty list reads as nil.
func readList(s string) ([]string, error) {
	var l []string
	if err := json.Unmarshal([]byte(s), &l); err != nil || len(l) == 0 {
		return nil, err
	}
	return l, nil
}

// readTools is a tools column: NULL is nil (every tool), [] is empty (none).
func readTools(s sql.NullString) ([]string, error) {
	if !s.Valid {
		return nil, nil
	}
	l := []string{}
	return l, json.Unmarshal([]byte(s.String), &l)
}

const botCols = `b.id, b.name, b.host, COALESCE(b.project_id, ''), b.template, b.template_key, COALESCE(b.model, ''), b.effort, b.tools, b.disallowed_tools, b.access, COALESCE(b.github_identity, ''), b.askers, b.avatar, b.paused, b.first_run, b.kickoff, b.kickoff_error, b.terminal, b.look_around, b.tidy_up, b.code_work, b.open_at_once, b.ticket_quiet, b.ticket_only_found, b.tickets, b.bot_wakes, b.agent, b.workers, b.runs_on, b.remote_home, b.created_at, b.position,
	(SELECT json_group_array(project_id) FROM (SELECT project_id FROM bot_projects WHERE bot_id = b.id ORDER BY position)),
	COALESCE(b.pinned_at, 0), b.new_work, b.keep_to, b.brief, b.reviews,
	(SELECT json_group_array(rule) FROM (SELECT rule FROM bot_allow WHERE bot_id = b.id ORDER BY added_at, rule))`

func scanBot(row scanner) (Bot, error) {
	var b Bot
	var tools, workers sql.NullString
	var disallowed, askers, ticketQuiet, botWakes, projects, keepTo, allow string
	err := row.Scan(&b.ID, &b.Name, &b.Host, &b.Project, &b.Template, &b.TemplateKey, &b.Model, &b.Effort, &tools, &disallowed,
		&b.Access, &b.GitHubIdentity, &askers, &b.Avatar, &b.Paused, &b.FirstRun, &b.Kickoff, &b.KickoffError, &b.Terminal, &b.LookAround, &b.TidyUp, &b.CodeWork, &b.OpenAtOnce, &ticketQuiet, &b.TicketOnlyFound, &b.Tickets, &botWakes, &b.Agent, &workers, &b.RunsOn, &b.RemoteHome, &b.CreatedAt, &b.Position,
		&projects, &b.PinnedAt, &b.NewWork, &keepTo, &b.Brief, &b.Reviews, &allow)
	if errors.Is(err, sql.ErrNoRows) {
		return Bot{}, ErrUnknown
	}
	if err != nil {
		return Bot{}, err
	}
	if b.Tools, err = readTools(tools); err != nil {
		return Bot{}, err
	}
	if b.Workers, err = readTools(workers); err != nil {
		return Bot{}, err
	}
	if b.DisallowedTools, err = readList(disallowed); err != nil {
		return Bot{}, err
	}
	if b.Askers, err = readList(askers); err != nil {
		return Bot{}, err
	}
	if b.QuietTicketChanges, err = readList(ticketQuiet); err != nil {
		return Bot{}, err
	}
	if b.BotWakes, err = readBotWakes(botWakes); err != nil {
		return Bot{}, err
	}
	if b.Projects, err = readList(projects); err != nil {
		return Bot{}, err
	}
	// A project removed from the list takes its row with it; the next one leads.
	if len(b.Projects) > 0 {
		b.Project = b.Projects[0]
	}
	if b.KeepTo, err = readList(keepTo); err != nil {
		return Bot{}, err
	}
	if b.Allow, err = readList(allow); err != nil {
		return Bot{}, err
	}
	return b, nil
}

// bots reads the bots `SELECT … FROM bots b <rest>` finds, closing its rows before it returns.
func bots(q querier, rest string, args ...any) ([]Bot, error) {
	rows, err := q.Query(`SELECT `+botCols+` FROM bots b `+rest, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Bot
	for rows.Next() {
		b, err := scanBot(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, b)
	}
	return out, rows.Err()
}

// Bots is every bot of this host, in order: never a copy it runs for another computer.
func (s *Store) Bots() ([]Bot, error) { return bots(s.db, `WHERE b.host = '' ORDER BY b.position`) }

// Bot is bot id; ErrUnknown when there is none.
func (s *Store) Bot(id string) (Bot, error) {
	return scanBot(s.db.QueryRow(`SELECT `+botCols+` FROM bots b WHERE b.id = ?`, id))
}

// BotByName is this host's bot called name, ignoring case.
func (s *Store) BotByName(name string) (Bot, error) {
	return scanBot(s.db.QueryRow(`SELECT `+botCols+` FROM bots b WHERE b.host = '' AND b.name = ? COLLATE NOCASE`, strings.TrimSpace(name)))
}

// prepareBot checks b and gives it an id, the defaults and its creation time.
func prepareBot(b Bot, now int64) (Bot, error) {
	b.Name = strings.TrimSpace(b.Name)
	if b.Name == "" {
		return Bot{}, errors.New("a bot needs a name")
	}
	b.Access = cmp.Or(b.Access, "auto")
	b.CodeWork = cmp.Or(b.CodeWork, CodeTodo)
	b.OpenAtOnce = cmp.Or(b.OpenAtOnce, DefaultOpenAtOnce)
	b.NewWork = cmp.Or(b.NewWork, NewWorkAsk)
	b = withProjects(b)
	if err := checkBot(b); err != nil {
		return Bot{}, err
	}
	b.ID, b.CreatedAt = NewID("bot_", 10), now
	return b, nil
}

func insertBot(q querier, b *Bot) error {
	*b = withProjects(*b)
	if err := q.QueryRow(`INSERT INTO bots (id, name, host, project_id, template, template_key, model, effort, tools, disallowed_tools, access, github_identity, askers, avatar, paused, first_run, terminal, look_around, tidy_up, code_work, open_at_once, ticket_quiet, tickets, agent, workers, pinned_at, new_work, keep_to, brief, reviews, created_at, position)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM bots)) RETURNING position`,
		b.ID, b.Name, b.Host, null(b.Project), b.Template, b.TemplateKey, null(b.Model), b.Effort, nullList(b.Tools), jsonList(b.DisallowedTools),
		b.Access, null(b.GitHubIdentity), jsonList(b.Askers), b.Avatar, b.Paused, b.FirstRun, b.Terminal, b.LookAround, b.TidyUp, b.CodeWork, b.OpenAtOnce, jsonList(b.QuietTicketChanges), b.Tickets, b.Agent, nullList(b.Workers),
		nullTime(b.PinnedAt), cmp.Or(b.NewWork, NewWorkAsk), jsonList(b.KeepTo), b.Brief, b.Reviews, b.CreatedAt).Scan(&b.Position); err != nil {
		return err
	}
	if err := setProjects(q, b.ID, b.Projects); err != nil {
		return err
	}
	return setAllow(q, b.ID, nil, b.Allow, b.CreatedAt)
}

// nameTaken says whether a bot of host other than except has name, ignoring case as FindAny does; the unique index
// folds only ASCII, so it alone would let "Écho" and "écho" both in.
func nameTaken(q querier, host, name, except string) (bool, error) {
	rows, err := q.Query(`SELECT name FROM bots WHERE host = ? AND id <> ?`, host, except)
	if err != nil {
		return false, err
	}
	defer rows.Close()
	for rows.Next() {
		var other string
		if err := rows.Scan(&other); err != nil {
			return false, err
		}
		if strings.EqualFold(other, name) {
			return true, nil
		}
	}
	return false, rows.Err()
}

// CreateBot makes bot b with its folder: SOUL.md holding soul, an empty MEMORY.md, memory/ and skills/
// holding skills. It gets its id, position and creation time; a new bot asks before acting unless b says.
func (s *Store) CreateBot(b Bot, soul []byte, skills map[string][]byte, now int64) (Bot, error) {
	return s.createBot(b, soul, skills, true, now)
}

// CreateBotFromBot is CreateBot for a bot another bot made: soul and skills are checked as a bot draft's, each skill
// goes to skills/<name>/SKILL.md, and none is approved until the owner approves it.
func (s *Store) CreateBotFromBot(b Bot, soul string, skills []SkillDraft, now int64) (Bot, error) {
	if err := (BotDraft{Name: b.Name, Soul: soul, Skills: skills}).check(); err != nil {
		return Bot{}, err
	}
	files := make(map[string][]byte, len(skills))
	for _, sk := range skills {
		files[sk.Name+"/SKILL.md"] = []byte(sk.Body)
	}
	return s.createBot(b, []byte(soul), files, false, now)
}

func (s *Store) createBot(b Bot, soul []byte, skills map[string][]byte, approveSkills bool, now int64) (Bot, error) {
	err := s.change(func() error {
		var err error
		if b, err = prepareBot(b, now); err != nil {
			return err
		}
		if taken, err := nameTaken(s.db, b.Host, b.Name, ""); err != nil {
			return err
		} else if taken {
			return ErrNameTaken
		}
		if err := seedBot(s.state, b.ID, soul, skills); err != nil {
			return err
		}
		if err := s.inTx(func(tx *sql.Tx) error {
			if err := insertBot(tx, &b); err != nil {
				return err
			}
			if !approveSkills {
				return nil
			}
			return approveSeeded(tx, b.ID, skills, now)
		}); err != nil {
			os.RemoveAll(BotDir(s.state, b.ID))
			return err
		}
		return nil
	})
	if err != nil {
		return Bot{}, err
	}
	return b, nil
}

// SetBotTerminal records bot id's home chat.
func (s *Store) SetBotTerminal(id, terminal string) error {
	return s.change(func() error { return updateOne(s.db, `UPDATE bots SET terminal = ? WHERE id = ?`, terminal, id) })
}

// SetHome records the Home chat bot id opened on runsOn ("" for this computer): its terminal here, or its session on
// that host. ErrUnknown, changing nothing, once the bot runs elsewhere.
func (s *Store) SetHome(id, runsOn, terminal, remote string) error {
	return s.change(func() error {
		return updateOne(s.db, `UPDATE bots SET terminal = ?, remote_home = ? WHERE id = ? AND runs_on = ?`, terminal, remote, id, runsOn)
	})
}

// updateOne runs an UPDATE meant for one row; ErrUnknown when it found none.
func updateOne(q querier, query string, args ...any) error {
	res, err := q.Exec(query, args...)
	if err != nil {
		return err
	}
	if n, err := res.RowsAffected(); err != nil {
		return err
	} else if n == 0 {
		return ErrUnknown
	}
	return nil
}

// DeleteBot moves bot id's folder to the trash and deletes it; it leaves its groups. Its runs' records stay: a guard reading one fails closed.
func (s *Store) DeleteBot(id string) error {
	return s.change(func() error {
		if _, err := s.Bot(id); err != nil {
			return err
		}
		if err := s.inTx(func(tx *sql.Tx) error {
			if err := dropRulesFrom(tx, id); err != nil {
				return err
			}
			if _, err := tx.Exec(`DELETE FROM bots WHERE id = ?`, id); err != nil {
				return err
			}
			return s.trashDir(BotDir(s.state, id))
		}); err != nil {
			return err
		}
		if s.Dropped != nil {
			s.Dropped(id)
		}
		os.RemoveAll(s.sentDir(id))
		return nil
	})
}

// UniqueName is base when no bot of this host has it, else the first free of "base 2", "base 3", ….
func (s *Store) UniqueName(base string) string {
	name, _ := uniqueName(s.db, base, nil)
	return name
}

// uniqueName is UniqueName with the names in taken counted as used too.
func uniqueName(q querier, base string, taken []string) (string, error) {
	for n := 1; ; n++ {
		name := base
		if n > 1 {
			name = fmt.Sprintf("%s %d", base, n)
		}
		if slices.ContainsFunc(taken, func(t string) bool { return strings.EqualFold(t, name) }) {
			continue
		}
		if hit, err := nameTaken(q, "", name, ""); err != nil || !hit {
			return name, err
		}
	}
}

const groupCols = `g.id, g.name, COALESCE(g.project_id, ''), g.template, g.github_identity, g.folder, g.created_at, g.position`

func scanGroup(row scanner) (Group, error) {
	var g Group
	err := row.Scan(&g.ID, &g.Name, &g.Project, &g.Template, &g.GitHubIdentity, &g.Folder, &g.CreatedAt, &g.Position)
	if errors.Is(err, sql.ErrNoRows) {
		return Group{}, ErrUnknown
	}
	return g, err
}

func groups(q querier, rest string, args ...any) ([]Group, error) {
	rows, err := q.Query(`SELECT `+groupCols+` FROM bot_groups g `+rest, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Group
	for rows.Next() {
		g, err := scanGroup(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, g)
	}
	return out, rows.Err()
}

// Groups is every group, in order.
func (s *Store) Groups() ([]Group, error) { return groups(s.db, `ORDER BY g.position`) }

// Group is group id; ErrUnknown when there is none.
func (s *Store) Group(id string) (Group, error) {
	return scanGroup(s.db.QueryRow(`SELECT `+groupCols+` FROM bot_groups g WHERE g.id = ?`, id))
}

// GroupsOf is the groups bot botID is in, in group order.
func (s *Store) GroupsOf(botID string) ([]Group, error) {
	return groups(s.db, `JOIN group_members m ON m.group_id = g.id WHERE m.bot_id = ? ORDER BY g.position`, botID)
}

// Members is group groupID's bots, in member order.
func (s *Store) Members(groupID string) ([]Bot, error) {
	return bots(s.db, `JOIN group_members m ON m.bot_id = b.id WHERE m.group_id = ? ORDER BY m.position`, groupID)
}

// prepareGroup checks g and gives it an id, a folder, the App identity when it names none, and its time. It reads
// through q, so a write that holds the one connection in a transaction checks a group by the same rules.
func prepareGroup(q querier, g Group, now int64) (Group, error) {
	g.ID, g.Name = cmp.Or(g.ID, NewID("grp_", 10)), strings.TrimSpace(g.Name)
	g.Folder, g.GitHubIdentity = cmp.Or(g.Folder, "groups/"+g.ID), cmp.Or(g.GitHubIdentity, IdentityApp)
	g.CreatedAt = now
	switch {
	case g.Name == "":
		return Group{}, errors.New("a group needs a name")
	case !filepath.IsLocal(g.Folder):
		return Group{}, fmt.Errorf("folder %q leaves the state folder", g.Folder)
	case g.GitHubIdentity != IdentityApp && g.GitHubIdentity != IdentityOwner:
		return Group{}, fmt.Errorf("%q isn't a GitHub identity", g.GitHubIdentity)
	}
	if _, err := scanGroup(q.QueryRow(`SELECT `+groupCols+` FROM bot_groups g WHERE g.id = ?`, g.ID)); err == nil {
		return Group{}, fmt.Errorf("a group %q already exists", g.ID)
	} else if !errors.Is(err, ErrUnknown) {
		return Group{}, err
	}
	return g, nil
}

func insertGroup(q querier, g *Group) error {
	return q.QueryRow(`INSERT INTO bot_groups (id, name, project_id, template, github_identity, folder, created_at, position)
VALUES (?, ?, ?, ?, ?, ?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM bot_groups)) RETURNING position`,
		g.ID, g.Name, null(g.Project), g.Template, g.GitHubIdentity, g.Folder, g.CreatedAt).Scan(&g.Position)
}

// addMembers puts ids in group, after its members, in order, taking each out of the group it was in.
func addMembers(q querier, group string, ids []string) error {
	for _, id := range ids {
		var ok bool
		if err := q.QueryRow(`SELECT EXISTS (SELECT 1 FROM bots WHERE id = ?)`, id).Scan(&ok); err != nil {
			return err
		} else if !ok {
			return fmt.Errorf("bot %s: %w", id, ErrUnknown)
		}
		if _, err := q.Exec(`DELETE FROM group_members WHERE bot_id = ?`, id); err != nil {
			return err
		}
		if _, err := q.Exec(`INSERT INTO group_members (group_id, bot_id, position) VALUES (?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM group_members WHERE group_id = ?))`, group, id, group); err != nil {
			return err
		}
	}
	return nil
}

// CreateGroup makes group g with members, in order. Its folder is made with NOTES.md; one already there keeps what
// it holds.
func (s *Store) CreateGroup(g Group, members []string, now int64) (Group, error) {
	err := s.change(func() error {
		var err error
		if g, err = prepareGroup(s.db, g, now); err != nil {
			return err
		}
		if err := seedGroup(s.state, g, []byte(groupNotes)); err != nil {
			return err
		}
		return s.inTx(func(tx *sql.Tx) error {
			if err := insertGroup(tx, &g); err != nil {
				return err
			}
			return addMembers(tx, g.ID, members)
		})
	})
	if err != nil {
		return Group{}, err
	}
	return g, nil
}

// DeleteGroup moves group id's folder to the trash and deletes it. Its members stay, as bots: deleting a group
// never deletes its bots, for a group made from a template too. A folder that can't be trashed keeps every row.
// Sessions stay, as ordinary sessions.
func (s *Store) DeleteGroup(id string) error {
	return s.change(func() error {
		g, err := s.Group(id)
		if err != nil {
			return err
		}
		if err := s.trashDir(GroupDir(s.state, g)); err != nil {
			return err
		}
		_, err = s.db.Exec(`DELETE FROM bot_groups WHERE id = ?`, id)
		return err
	})
}

// Shares is the first group, in group order, that bots a and b are both in.
func (s *Store) Shares(a, b string) (group string, ok bool, err error) {
	err = s.db.QueryRow(`SELECT g.id FROM bot_groups g JOIN group_members x ON x.group_id = g.id JOIN group_members y ON y.group_id = g.id
WHERE x.bot_id = ? AND y.bot_id = ? ORDER BY g.position LIMIT 1`, a, b).Scan(&group)
	if errors.Is(err, sql.ErrNoRows) {
		return "", false, nil
	}
	return group, err == nil, err
}

// Find resolves name for a caller: a bot's name (case-insensitive), else a template key ("tech-lead") as an
// alias, among the bots sharing a group with callerBotID, in group then member order. ErrNotMember when none.
func (s *Store) Find(callerBotID, name string) (Bot, error) {
	near, err := bots(s.db, `JOIN group_members m ON m.bot_id = b.id JOIN bot_groups g ON g.id = m.group_id
WHERE m.group_id IN (SELECT group_id FROM group_members WHERE bot_id = ?) ORDER BY g.position, m.position`, callerBotID)
	if err != nil {
		return Bot{}, err
	}
	name = strings.TrimSpace(name)
	if i := slices.IndexFunc(near, func(b Bot) bool { return strings.EqualFold(b.Name, name) }); i >= 0 {
		return near[i], nil
	}
	if i := slices.IndexFunc(near, func(b Bot) bool { return b.TemplateKey != "" && strings.EqualFold(b.TemplateKey, name) }); i >= 0 {
		return near[i], nil
	}
	return Bot{}, ErrNotMember
}
