package botstore

import (
	"cmp"
	"database/sql"
	"errors"
	"fmt"
	"regexp"
	"slices"
	"strings"
	"time"

	"pocketd/internal/providers"
)

// BotPatch is what bot.update changes; a nil field keeps what the bot has. Project is a project id, "" for none;
// Projects replaces the whole list, and wins over Project. Job rewrites only SOUL.md's first paragraph.
// Tools: a pointer to a nil list gives the bot every built-in tool again, a pointer to an empty list none.
type BotPatch struct {
	Name, Project, Model, Effort, Access, GitHubIdentity, Avatar, CodeWork, Agent, RunsOn, NewWork, Job *string
	Tools, DisallowedTools, Askers, QuietTicketChanges, Workers, Projects, KeepTo, Allow                *[]string
	Paused, TicketOnlyFound, Tickets, Pinned, Reviews                                                   *bool
	OpenAtOnce                                                                                          *int
	BotWakes                                                                                            *[]BotWake
}

// noJob is a starter soul's first paragraph when the owner gave no job.
const noJob = "What I do isn't written yet: I ask my owner in our first chat and write it here."

// StarterSoul is a new bot's SOUL.md: job, the sentence its owner gave, as the first paragraph (on one line, so it
// stays one paragraph), and a heading the bot's first-run setup fills.
func StarterSoul(job string) []byte {
	job = strings.Join(strings.Fields(job), " ")
	if job == "" {
		job = noJob
	}
	return []byte(job + "\n\n## How I work\n\nNot written yet: I write it here once my first chats show it.\n")
}

// Job is what soul says the bot is for: its first paragraph, on one line. A soul that opens with a heading, or still
// holds the starter's placeholder, has none.
func Job(soul string) string {
	job, _ := splitJob(soul)
	if job == noJob {
		return ""
	}
	return job
}

// WithJob is soul with its first paragraph replaced by job, on one line; a soul that opens with a heading gets job
// above it. A blank job puts back the starter's placeholder.
func WithJob(soul, job string) string {
	job = cmp.Or(strings.Join(strings.Fields(job), " "), noJob)
	if _, rest := splitJob(soul); rest != "" {
		return job + "\n\n" + rest
	}
	return job + "\n"
}

var paragraphBreak = regexp.MustCompile(`\n[ \t]*\n`)

// splitJob is soul's first paragraph, joined onto one line ("" when soul opens with a heading), and what follows it.
func splitJob(soul string) (job, rest string) {
	soul = strings.TrimLeft(strings.ReplaceAll(soul, "\r\n", "\n"), "\n")
	if strings.HasPrefix(soul, "#") {
		return "", soul
	}
	para, rest := soul, ""
	if at := paragraphBreak.FindStringIndex(soul); at != nil {
		para, rest = soul[:at[0]], soul[at[1]:]
	}
	return strings.Join(strings.Fields(para), " "), strings.TrimLeft(rest, "\n")
}

// BotJob is bot id's job as its SOUL.md says now; "" when it has none or the file can't be read.
func (s *Store) BotJob(id string) string {
	soul, err := readPlain(BotDir(s.state, id), "SOUL.md")
	if err != nil {
		return ""
	}
	return Job(string(soul))
}

// UpdateBot changes what p names on bot id and gives the bot as it now is. A name another bot of its host has,
// ignoring case, is ErrNameTaken; a blank name, or an access or GitHub identity a bot can't have, changes nothing.
func (s *Store) UpdateBot(id string, p BotPatch) (Bot, error) {
	var b Bot
	err := s.change(func() error {
		old, err := s.Bot(id)
		if err != nil {
			return err
		}
		if b, err = patched(old, p, time.Now().UnixMilli()); err != nil {
			return err
		}
		if p.BotWakes != nil {
			for _, w := range b.BotWakes {
				if _, err := s.Bot(w.From); err != nil {
					return fmt.Errorf("hand-off rule: %w", err)
				}
			}
		}
		if taken, err := nameTaken(s.db, b.Host, b.Name, b.ID); err != nil {
			return err
		} else if taken {
			return ErrNameTaken
		}
		var soul []byte
		if p.Job != nil {
			cur, err := readPlain(BotDir(s.state, b.ID), "SOUL.md")
			if err != nil {
				return err
			}
			soul = []byte(WithJob(string(cur), *p.Job))
		}
		if err := s.inTx(func(tx *sql.Tx) error {
			if err := updateOne(tx, `UPDATE bots SET name = ?, project_id = ?, model = ?, effort = ?, tools = ?, disallowed_tools = ?, access = ?, github_identity = ?, askers = ?, avatar = ?, paused = ?, code_work = ?, open_at_once = ?, ticket_quiet = ?, ticket_only_found = ?, tickets = ?, bot_wakes = ?, agent = ?, workers = ?, runs_on = ?, remote_home = ?, pinned_at = ?, new_work = ?, keep_to = ?, reviews = ? WHERE id = ?`,
				b.Name, null(b.Project), null(b.Model), b.Effort, nullList(b.Tools), jsonList(b.DisallowedTools), b.Access,
				null(b.GitHubIdentity), jsonList(b.Askers), b.Avatar, b.Paused, b.CodeWork, b.OpenAtOnce, jsonList(b.QuietTicketChanges), b.TicketOnlyFound, b.Tickets, jsonBotWakes(b.BotWakes), b.Agent, nullList(b.Workers), b.RunsOn, b.RemoteHome,
				nullTime(b.PinnedAt), b.NewWork, jsonList(b.KeepTo), b.Reviews, b.ID); err != nil {
				return err
			}
			if p.Projects != nil || p.Project != nil {
				if err := setProjects(tx, b.ID, b.Projects); err != nil {
					return err
				}
			}
			// A Home chat lives for many turns, so the owner's new access reaches it now, not at the next chat.
			if p.Access != nil {
				if _, err := tx.Exec(`UPDATE bot_runs SET effective_mode = ? WHERE bot_id = ? AND kind = ? AND parent_run = ''`, b.Access, b.ID, KindChat); err != nil {
					return err
				}
			}
			if p.Allow == nil {
				return nil
			}
			return setAllow(tx, b.ID, old.Allow, b.Allow, time.Now().UnixMilli())
		}); err != nil {
			return err
		}
		if soul == nil {
			return nil
		}
		return replaceFile(BotDir(s.state, b.ID), "SOUL.md", soul)
	})
	if err != nil {
		return Bot{}, err
	}
	return b, nil
}

// patched is b with p applied at now, checked as a new bot is.
func patched(b Bot, p BotPatch, now int64) (Bot, error) {
	old := b
	for dst, v := range map[*string]*string{&b.Name: p.Name, &b.Project: p.Project, &b.Model: p.Model, &b.Effort: p.Effort,
		&b.Access: p.Access, &b.GitHubIdentity: p.GitHubIdentity, &b.Avatar: p.Avatar, &b.CodeWork: p.CodeWork, &b.Agent: p.Agent, &b.RunsOn: p.RunsOn, &b.NewWork: p.NewWork} {
		if v != nil {
			*dst = *v
		}
	}
	for dst, v := range map[*[]string]*[]string{&b.Tools: p.Tools, &b.DisallowedTools: p.DisallowedTools, &b.Askers: p.Askers, &b.QuietTicketChanges: p.QuietTicketChanges, &b.Workers: p.Workers, &b.KeepTo: p.KeepTo, &b.Allow: p.Allow} {
		if v != nil {
			*dst = *v
		}
	}
	switch {
	case p.Projects != nil:
		b.Projects = *p.Projects
		b.Project = ""
	case p.Project != nil:
		b.Projects = nil
	}
	b = withProjects(b)
	if p.Pinned != nil && *p.Pinned != (b.PinnedAt != 0) {
		b.PinnedAt = 0
		if *p.Pinned {
			b.PinnedAt = now
		}
	}
	// A model and effort name one harness's: a switch that names none goes back to the new harness's defaults.
	if switched := b.Harness() != old.Harness(); switched && p.Model == nil {
		b.Model = ""
	}
	if switched := b.Harness() != old.Harness(); switched && p.Effort == nil {
		b.Effort = ""
	}
	// A Home chat runs where its bot does: a move leaves the one on the old computer behind.
	if b.RunsOn != old.RunsOn {
		b.RemoteHome = ""
	}
	if p.Paused != nil {
		b.Paused = *p.Paused
	}
	if p.Reviews != nil {
		b.Reviews = *p.Reviews
	}
	if p.OpenAtOnce != nil {
		b.OpenAtOnce = *p.OpenAtOnce
	}
	if p.TicketOnlyFound != nil {
		b.TicketOnlyFound = *p.TicketOnlyFound
	}
	if p.Tickets != nil {
		b.Tickets = *p.Tickets
	}
	if p.BotWakes != nil {
		b.BotWakes = *p.BotWakes
	}
	b.Name = strings.TrimSpace(b.Name)
	return b, checkBot(b)
}

// MaxOpenAtOnce bounds a bot's open tickets. It repeats proto.MaxOpenAtOnce: proto imports bots, which imports
// botstore, so botstore can't import proto.
const MaxOpenAtOnce = 12

// checkBot refuses a bot no row may hold: no name, an access a bot can't have, an unknown GitHub identity or code
// work setting, an open-ticket cap out of range.
func checkBot(b Bot) error {
	if !slices.Contains([]string{CodeNever, CodeTodo, CodeQueued}, b.CodeWork) {
		return fmt.Errorf("%q isn't a code work setting", b.CodeWork)
	}
	if b.OpenAtOnce < 1 || b.OpenAtOnce > MaxOpenAtOnce {
		return fmt.Errorf("a bot keeps 1 to %d tickets open, not %d", MaxOpenAtOnce, b.OpenAtOnce)
	}
	for _, w := range b.QuietTicketChanges {
		if !slices.Contains(TicketWakeKinds, w) {
			return fmt.Errorf("%q isn't a ticket change a bot can be woken by", w)
		}
	}
	if b.Name == "" {
		return errors.New("a bot needs a name")
	}
	if !slices.Contains([]string{NewWorkNow, NewWorkAsk}, b.NewWork) {
		return fmt.Errorf("%q isn't how new work starts", b.NewWork)
	}
	if !distinctText(b.Projects) {
		return errors.New("a bot's projects are distinct and named")
	}
	if !distinctText(b.Allow) {
		return errors.New("a bot's commands without asking are distinct and not blank")
	}
	for _, f := range b.KeepTo {
		if !localPath(f) {
			return fmt.Errorf("%q isn't a folder inside the project", f)
		}
	}
	if _, ok := modeRank[b.Access]; !ok || b.Access == "settings" {
		return fmt.Errorf("%q isn't an access a bot can have", b.Access)
	}
	if !slices.Contains([]string{"", IdentityApp, IdentityOwner}, b.GitHubIdentity) {
		return fmt.Errorf("%q isn't a GitHub identity", b.GitHubIdentity)
	}
	return checkBotWakes(b)
}

// Harness is the harness b runs on.
func (b Bot) Harness() string { return cmp.Or(b.Agent, providers.Claude.ID) }

// WorkerHarnesses are the harnesses b's workers may run on: those its owner allowed, else its own.
func (b Bot) WorkerHarnesses() []string {
	if len(b.Workers) > 0 {
		return b.Workers
	}
	return []string{b.Harness()}
}

// withProjects keeps b.Project the first of b.Projects, taking b.Project as the only one when the list is empty.
func withProjects(b Bot) Bot {
	if len(b.Projects) == 0 && b.Project != "" {
		b.Projects = []string{b.Project}
	}
	b.Project = ""
	if len(b.Projects) > 0 {
		b.Project = b.Projects[0]
	}
	return b
}

// setProjects makes projects, in order, bot id's whole list.
func setProjects(q querier, id string, projects []string) error {
	if _, err := q.Exec(`DELETE FROM bot_projects WHERE bot_id = ?`, id); err != nil {
		return err
	}
	for i, p := range projects {
		if _, err := q.Exec(`INSERT INTO bot_projects (bot_id, project_id, position) VALUES (?, ?, ?)`, id, p, i); err != nil {
			return err
		}
	}
	return nil
}

// setAllow makes rules bot id's commands without asking: a rule it kept keeps when it was added, a new one is added at
// now, in the order given.
func setAllow(q querier, id string, old, rules []string, now int64) error {
	for _, r := range old {
		if !slices.Contains(rules, r) {
			if _, err := q.Exec(`DELETE FROM bot_allow WHERE bot_id = ? AND rule = ?`, id, r); err != nil {
				return err
			}
		}
	}
	for i, r := range rules {
		if _, err := q.Exec(`INSERT INTO bot_allow (bot_id, rule, added_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING`, id, r, now+int64(i)); err != nil {
			return err
		}
	}
	return nil
}

// AllowCommand adds rule to the commands bot id runs without asking; one it has stays as it is.
func (s *Store) AllowCommand(id, rule string) error {
	return s.change(func() error {
		if _, err := s.Bot(id); err != nil {
			return err
		}
		return setAllow(s.db, id, nil, []string{rule}, time.Now().UnixMilli())
	})
}

// distinctText says l holds no blank and no repeat.
func distinctText(l []string) bool {
	seen := map[string]bool{}
	for _, v := range l {
		if strings.TrimSpace(v) == "" || seen[v] {
			return false
		}
		seen[v] = true
	}
	return true
}

// nullTime stores 0 as NULL.
func nullTime(ms int64) any {
	if ms == 0 {
		return nil
	}
	return ms
}
