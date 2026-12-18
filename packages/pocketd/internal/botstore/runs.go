package botstore

import (
	"cmp"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"slices"
)

// Run is a row of bot_runs: one bot run or worker, bound to the claude session pocketd chose for it and,
// once it started, to that claude process. The guard trusts a run only while all of them match.
type Run struct {
	ID, BotID, Kind, ParentRun, Root                              string
	Chain                                                         []string // bot ids, root..this bot; a worker adds none
	Depth                                                         int      // hops below the root
	Group, Identity, EffectiveMode, Approver, Project, Automation string
	Tools                                                         []string // nil = the bot's
	SessionID                                                     string
	ClaudePID                                                     int   // 0 = not bound yet: every tool call is denied
	ClaudeStarted                                                 int64 // unix ms
	Terminal, Agent                                               string
	Repo                                                          string // github.com "owner/name" the run was launched for; "" = none yet
	CreatedAt                                                     int64
}

// RunSpec is what a launch asks for; NewRun derives the rest from the parent run and the bot.
type RunSpec struct {
	BotID      string
	Kind       string
	Parent     string   // parent run id; "" for a root
	Group      string   // the group the job came through; "" = the parent's, else the bot's first group
	Project    string   // project id; "" = the parent's for a worker, else the bot's
	Automation string   // automation id, for kind automation
	Access     string   // the mode the launch asked for: a root's (an automation's access), or the one orch stepped a child down to; "" = none
	Approver   string   // for a root: the person who started it (Owner), or the automation's enabled_by
	Tools      []string // a narrowing; nil = none
}

var kinds = []string{KindChat, KindDelegated, KindWorker, KindAutomation}

const runCols = `id, bot_id, kind, parent_run, chain_root, chain, depth, group_id, identity, effective_mode, approver, project_id, automation, tools, session_id, claude_pid, claude_started_at, terminal, agent, repo, created_at`

func scanRun(row scanner) (Run, error) {
	var r Run
	var chain string
	var tools sql.NullString
	err := row.Scan(&r.ID, &r.BotID, &r.Kind, &r.ParentRun, &r.Root, &chain, &r.Depth, &r.Group, &r.Identity, &r.EffectiveMode, &r.Approver,
		&r.Project, &r.Automation, &tools, &r.SessionID, &r.ClaudePID, &r.ClaudeStarted, &r.Terminal, &r.Agent, &r.Repo, &r.CreatedAt)
	if errors.Is(err, sql.ErrNoRows) {
		return Run{}, ErrUnknown
	}
	if err != nil {
		return Run{}, err
	}
	if err := json.Unmarshal([]byte(chain), &r.Chain); err != nil {
		return Run{}, err
	}
	if r.Tools, err = readTools(tools); err != nil {
		return Run{}, err
	}
	return r, nil
}

func insertRun(q querier, r Run) error {
	_, err := q.Exec(`INSERT INTO bot_runs (`+runCols+`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		r.ID, r.BotID, r.Kind, r.ParentRun, r.Root, jsonList(r.Chain), r.Depth, r.Group, r.Identity, r.EffectiveMode, r.Approver,
		r.Project, r.Automation, nullList(r.Tools), r.SessionID, r.ClaudePID, r.ClaudeStarted, r.Terminal, r.Agent, r.Repo, r.CreatedAt)
	return err
}

// NewRun records a run of spec bound to claude session sessionID, not yet bound to a process. A child takes
// its chain from its parent, the strictest of the parent's mode and its bot's, and the parent's approver; a
// worker is its parent bot's, with the parent's chain, depth, identity, approver and repository. It never checks the
// chain: botstore.CheckHop does.
func (s *Store) NewRun(spec RunSpec, sessionID string, now int64) (Run, error) {
	var r Run
	err := s.change(func() error {
		var err error
		r, err = s.newRun(spec, sessionID, now)
		return err
	})
	return r, err
}

func (s *Store) newRun(spec RunSpec, sessionID string, now int64) (Run, error) {
	if !slices.Contains(kinds, spec.Kind) {
		return Run{}, fmt.Errorf("%q isn't a kind of run", spec.Kind)
	}
	if sessionID == "" {
		return Run{}, errors.New("a run needs the claude session id it is bound to")
	}
	r := Run{ID: NewID("run_", 16), Kind: spec.Kind, Automation: spec.Automation, SessionID: sessionID, CreatedAt: now}
	var parent *Run
	if spec.Parent != "" {
		p, err := s.Run(spec.Parent)
		if err != nil {
			return Run{}, fmt.Errorf("parent run %s: %w", spec.Parent, err)
		}
		parent = &p
	}
	if spec.Kind == KindWorker {
		if parent == nil {
			return Run{}, errors.New("a worker runs under a bot run")
		}
		bot, err := s.Bot(parent.BotID)
		if err != nil {
			return Run{}, err
		}
		r.BotID, r.ParentRun, r.Root, r.Chain, r.Depth = bot.ID, parent.ID, parent.Root, slices.Clone(parent.Chain), parent.Depth
		r.Group, r.Identity, r.Approver, r.Repo = cmp.Or(spec.Group, parent.Group), parent.Identity, parent.Approver, parent.Repo
		r.EffectiveMode, r.Project = Strictest(parent.EffectiveMode, bot.Access, spec.Access), cmp.Or(spec.Project, parent.Project)
		r.Tools = NarrowTools(parent.Tools, spec.Tools)
		return r, insertRun(s.db, r)
	}
	bot, err := s.Bot(spec.BotID)
	if err != nil {
		return Run{}, err
	}
	in, err := s.GroupsOf(bot.ID)
	if err != nil {
		return Run{}, err
	}
	r.BotID, r.Group = bot.ID, spec.Group
	if parent == nil {
		if spec.Approver == "" {
			return Run{}, errors.New("a chain's first run needs the person who approves its requests")
		}
		r.Root, r.Chain, r.Approver = r.ID, []string{bot.ID}, spec.Approver
		r.EffectiveMode = Strictest(spec.Access, bot.Access)
	} else {
		r.ParentRun, r.Root, r.Chain, r.Depth = parent.ID, parent.Root, append(slices.Clone(parent.Chain), bot.ID), parent.Depth+1
		r.Approver, r.EffectiveMode, r.Group = parent.Approver, Strictest(parent.EffectiveMode, bot.Access, spec.Access), cmp.Or(r.Group, parent.Group)
	}
	if r.Group == "" && len(in) > 0 {
		r.Group = in[0].ID
	}
	r.Identity, r.Project = ResolveIdentity(bot, r.Group, in), cmp.Or(spec.Project, bot.Project)
	r.Tools = NarrowTools(bot.Tools, spec.Tools)
	return r, insertRun(s.db, r)
}

// BindProcess records the claude process run runID started: its pid and start time (unix ms). Only pocketd
// calls it, right after the spawn; until then the guard denies every call of the run.
func (s *Store) BindProcess(runID string, pid int, started int64) error {
	if pid <= 0 {
		return fmt.Errorf("pid %d can't bind a run", pid)
	}
	return s.change(func() error {
		return updateOne(s.db, `UPDATE bot_runs SET claude_pid = ?, claude_started_at = ? WHERE id = ?`, pid, started, runID)
	})
}

// RecordRepo records repo as the github.com repository run runID was launched for, unless it has one already:
// the first launch decides it, and a later one never changes it (decision 7).
func (s *Store) RecordRepo(runID, repo string) error {
	if repo == "" {
		return errors.New("a run's repository can't be empty")
	}
	return s.change(func() error {
		_, err := s.db.Exec(`UPDATE bot_runs SET repo = ? WHERE id = ? AND repo = ''`, repo, runID)
		return err
	})
}

// ProjectOf is the id of the Project run works in, as memory scopes it: run's Project names a registered project by
// path (a worker) or id, and a Home run, whose Project is the bot's folder, is in the bot's first Project. A worker
// in no registered project is in none.
func (s *Store) ProjectOf(run Run) string {
	var id string
	if err := s.db.QueryRow(`SELECT id FROM projects WHERE id = ?1 OR path = ?1`, run.Project).Scan(&id); err == nil {
		return id
	}
	if run.Kind == KindWorker {
		return ""
	}
	bot, err := s.Bot(run.BotID)
	if err != nil {
		return ""
	}
	return bot.Project
}

// SetRecalled records the facts run runID's preamble quoted, in place of those it quoted before.
func (s *Store) SetRecalled(runID string, facts []Fact) error {
	raw, err := json.Marshal(facts)
	if err != nil {
		return err
	}
	if facts == nil {
		raw = []byte("[]")
	}
	return s.change(func() error {
		return updateOne(s.db, `UPDATE bot_runs SET recalled = ? WHERE id = ?`, string(raw), runID)
	})
}

// Recalled is what the run shown in agent was last told it remembers, by agent id: none for an agent no run shows.
func (s *Store) Recalled(agent string) ([]Fact, error) {
	if agent == "" {
		return nil, nil
	}
	var raw string
	err := s.db.QueryRow(`SELECT recalled FROM bot_runs WHERE agent = ? ORDER BY created_at DESC LIMIT 1`, agent).Scan(&raw)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	} else if err != nil {
		return nil, err
	}
	var out []Fact
	return out, json.Unmarshal([]byte(raw), &out)
}

// Bind records the terminal and agent run runID shows in, after its spawn and on each restore.
func (s *Store) Bind(runID, terminal, agent string) error {
	err := s.change(func() error {
		return updateOne(s.db, `UPDATE bot_runs SET terminal = ?, agent = ? WHERE id = ?`, terminal, agent, runID)
	})
	if err != nil || agent == "" || s.Homed == nil {
		return err
	}
	if r, err := s.Run(runID); err == nil && r.Kind == KindChat {
		s.Homed(r.BotID, agent)
	}
	return nil
}

// HomeAgents is every session that was a Home chat of bot.
func (s *Store) HomeAgents(bot string) ([]string, error) {
	return s.agentsOf(`bot_id = ? AND kind = '`+KindChat+`'`, bot)
}

// Run is run id; ErrUnknown when there is none.
func (s *Store) Run(id string) (Run, error) {
	return scanRun(s.db.QueryRow(`SELECT `+runCols+` FROM bot_runs WHERE id = ?`, id))
}

// RunOfAgent is the newest run shown as agent.
func (s *Store) RunOfAgent(agent string) (Run, error) { return s.runBy("agent", agent) }

// AgentsOf is every session a run of bot has been bound to.
func (s *Store) AgentsOf(bot string) ([]string, error) { return s.agentsOf(`bot_id = ?`, bot) }

func (s *Store) agentsOf(where, bot string) ([]string, error) {
	rows, err := s.db.Query(`SELECT DISTINCT agent FROM bot_runs WHERE agent != '' AND `+where, bot)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var a string
		if err := rows.Scan(&a); err != nil {
			return nil, err
		}
		out = append(out, a)
	}
	return out, rows.Err()
}

// RunOfTerminal is the newest run shown in terminal.
func (s *Store) RunOfTerminal(terminal string) (Run, error) { return s.runBy("terminal", terminal) }

func (s *Store) runBy(col, v string) (Run, error) {
	if v == "" {
		return Run{}, ErrUnknown
	}
	return scanRun(s.db.QueryRow(`SELECT `+runCols+` FROM bot_runs WHERE `+col+` = ? ORDER BY created_at DESC, rowid DESC LIMIT 1`, v))
}

// Root is the run at the root of r's chain; a root is its own.
func (s *Store) Root(r Run) (Run, error) {
	if r.Root == "" || r.Root == r.ID {
		return r, nil
	}
	return s.Run(r.Root)
}

// Delegator is the run that started r; ErrUnknown for a root.
func (s *Store) Delegator(r Run) (Run, error) {
	if r.ParentRun == "" {
		return Run{}, ErrUnknown
	}
	return s.Run(r.ParentRun)
}
