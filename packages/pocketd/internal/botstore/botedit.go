package botstore

import (
	"cmp"
	"errors"
	"fmt"
	"slices"
	"strings"

	"pocketd/internal/providers"
)

// BotPatch is what bot.update changes; a nil field keeps what the bot has. Project is a project id, "" for none.
// Tools: a pointer to a nil list gives the bot every built-in tool again, a pointer to an empty list none.
type BotPatch struct {
	Name, Project, Model, Effort, Access, GitHubIdentity, Avatar, CodeWork, Agent, RunsOn *string
	Tools, DisallowedTools, Askers, QuietTicketChanges, Workers                           *[]string
	Paused, TicketOnlyFound, Tickets                                                      *bool
	OpenAtOnce                                                                            *int
	BotWakes                                                                              *[]BotWake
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

// UpdateBot changes what p names on bot id and gives the bot as it now is. A name another bot of its host has,
// ignoring case, is ErrNameTaken; a blank name, or an access or GitHub identity a bot can't have, changes nothing.
func (s *Store) UpdateBot(id string, p BotPatch) (Bot, error) {
	var b Bot
	err := s.change(func() error {
		old, err := s.Bot(id)
		if err != nil {
			return err
		}
		if b, err = patched(old, p); err != nil {
			return err
		}
		if p.BotWakes != nil {
			for _, w := range b.BotWakes {
				if _, err := s.Bot(w.From); err != nil {
					return fmt.Errorf("hand-off rule: %w", err)
				}
			}
		}
		var taken bool
		if err := s.db.QueryRow(`SELECT EXISTS (SELECT 1 FROM bots WHERE host = ? AND name = ? COLLATE NOCASE AND id <> ?)`,
			b.Host, b.Name, b.ID).Scan(&taken); err != nil {
			return err
		}
		if taken {
			return ErrNameTaken
		}
		return updateOne(s.db, `UPDATE bots SET name = ?, project_id = ?, model = ?, effort = ?, tools = ?, disallowed_tools = ?, access = ?, github_identity = ?, askers = ?, avatar = ?, paused = ?, code_work = ?, open_at_once = ?, ticket_quiet = ?, ticket_only_found = ?, tickets = ?, bot_wakes = ?, agent = ?, workers = ?, runs_on = ?, remote_home = ? WHERE id = ?`,
			b.Name, null(b.Project), null(b.Model), b.Effort, nullList(b.Tools), jsonList(b.DisallowedTools), b.Access,
			null(b.GitHubIdentity), jsonList(b.Askers), b.Avatar, b.Paused, b.CodeWork, b.OpenAtOnce, jsonList(b.QuietTicketChanges), b.TicketOnlyFound, b.Tickets, jsonBotWakes(b.BotWakes), b.Agent, nullList(b.Workers), b.RunsOn, b.RemoteHome, b.ID)
	})
	if err != nil {
		return Bot{}, err
	}
	return b, nil
}

// patched is b with p applied, checked as a new bot is.
func patched(b Bot, p BotPatch) (Bot, error) {
	old := b
	for dst, v := range map[*string]*string{&b.Name: p.Name, &b.Project: p.Project, &b.Model: p.Model, &b.Effort: p.Effort,
		&b.Access: p.Access, &b.GitHubIdentity: p.GitHubIdentity, &b.Avatar: p.Avatar, &b.CodeWork: p.CodeWork, &b.Agent: p.Agent, &b.RunsOn: p.RunsOn} {
		if v != nil {
			*dst = *v
		}
	}
	for dst, v := range map[*[]string]*[]string{&b.Tools: p.Tools, &b.DisallowedTools: p.DisallowedTools, &b.Askers: p.Askers, &b.QuietTicketChanges: p.QuietTicketChanges, &b.Workers: p.Workers} {
		if v != nil {
			*dst = *v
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
