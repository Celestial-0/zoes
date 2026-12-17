package botstore

import (
	"database/sql"
	"errors"
	"fmt"
	"slices"
	"strings"
)

// ErrUnknownMember refuses a member list naming a bot that isn't there.
var ErrUnknownMember = errors.New("no such bot")

// GroupPatch is a change to a group; a nil field keeps what the group has.
type GroupPatch struct {
	Name           *string
	Members        *[]string // the whole member list, in order
	GitHubIdentity *string   // IdentityApp or IdentityOwner
}

// CheckRoster refuses members that name a bot twice or a bot that isn't there. A create checks with it before it
// seeds a folder.
func (s *Store) CheckRoster(members []string) error {
	return checkRoster(s.db, members)
}

func checkRoster(q querier, members []string) error {
	seen := make(map[string]bool, len(members))
	for _, id := range members {
		if seen[id] {
			return fmt.Errorf("bot %s is listed twice", id)
		}
		seen[id] = true
		var ok bool
		if err := q.QueryRow(`SELECT EXISTS (SELECT 1 FROM bots WHERE id = ?)`, id).Scan(&ok); err != nil {
			return err
		} else if !ok {
			return fmt.Errorf("bot %s: %w", id, ErrUnknownMember)
		}
	}
	return nil
}

// memberIDs is group's bot ids, in member order.
func memberIDs(q querier, group string) ([]string, error) {
	rows, err := q.Query(`SELECT bot_id FROM group_members WHERE group_id = ? ORDER BY position`, group)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			return nil, err
		}
		out = append(out, id)
	}
	return out, rows.Err()
}

// union is a's ids, then b's that a lacks.
func union(a, b []string) []string {
	out := slices.Clone(a)
	for _, id := range b {
		if !slices.Contains(out, id) {
			out = append(out, id)
		}
	}
	return out
}

// mates is every bot in a group that one of ids is in, group by group.
func mates(q querier, ids []string) ([]string, error) {
	var out []string
	for _, id := range ids {
		var group string
		err := q.QueryRow(`SELECT group_id FROM group_members WHERE bot_id = ?`, id).Scan(&group)
		if errors.Is(err, sql.ErrNoRows) {
			continue
		} else if err != nil {
			return nil, err
		}
		in, err := memberIDs(q, group)
		if err != nil {
			return nil, err
		}
		out = union(out, in)
	}
	return out, nil
}

// GroupMates is every bot in a group that one of ids is in: whose rosters moving ids elsewhere changes.
func (s *Store) GroupMates(ids []string) ([]string, error) {
	return mates(s.db, ids)
}

// MoveBot puts bot in group, or in none when group is "", in one transaction. It returns the bots whose roster
// changed: the bot and those it left and joined; nil when it was there already.
func (s *Store) MoveBot(bot, group string) ([]string, error) {
	var touched []string
	err := s.change(func() error {
		return s.inTx(func(tx *sql.Tx) error {
			if err := checkRoster(tx, []string{bot}); err != nil {
				return err
			}
			var joined []string
			if group != "" {
				if _, err := scanGroup(tx.QueryRow(`SELECT `+groupCols+` FROM bot_groups g WHERE g.id = ?`, group)); err != nil {
					return err
				}
				var err error
				if joined, err = memberIDs(tx, group); err != nil {
					return err
				}
			}
			left, err := mates(tx, []string{bot})
			if err != nil {
				return err
			}
			if slices.Contains(joined, bot) || group == "" && left == nil {
				return nil
			}
			touched = union(union(left, joined), []string{bot})
			if group == "" {
				_, err = tx.Exec(`DELETE FROM group_members WHERE bot_id = ?`, bot)
				return err
			}
			return addMembers(tx, group, []string{bot})
		})
	})
	if err != nil {
		return nil, err
	}
	return touched, nil
}

// UpdateGroup applies p to group id in one transaction. It returns the group as it now is and the bots whose roster
// changed (its members before, those who joined, then those the joiners left) when its name or members changed; nil otherwise. The GitHub identity applies to new runs only, so changing it alone touches nobody.
func (s *Store) UpdateGroup(id string, p GroupPatch) (Group, []string, error) {
	var g Group
	var touched []string
	err := s.change(func() error {
		return s.inTx(func(tx *sql.Tx) error {
			var err error
			if g, err = scanGroup(tx.QueryRow(`SELECT `+groupCols+` FROM bot_groups g WHERE g.id = ?`, id)); err != nil {
				return err
			}
			before, err := memberIDs(tx, id)
			if err != nil {
				return err
			}
			after := before
			if p.Members != nil {
				after = *p.Members
			}
			if err := checkRoster(tx, after); err != nil {
				return err
			}
			name, identity := g.Name, g.GitHubIdentity
			if p.Name != nil {
				if name = strings.TrimSpace(*p.Name); name == "" {
					return errors.New("a group needs a name")
				}
			}
			if p.GitHubIdentity != nil {
				if identity = *p.GitHubIdentity; identity != IdentityApp && identity != IdentityOwner {
					return fmt.Errorf("%q isn't a GitHub identity", identity)
				}
			}
			regrouped := !slices.Equal(before, after)
			var left []string
			if regrouped {
				if left, err = mates(tx, after); err != nil {
					return err
				}
				if _, err := tx.Exec(`DELETE FROM group_members WHERE group_id = ?`, id); err != nil {
					return err
				}
				if err := addMembers(tx, id, after); err != nil {
					return err
				}
			}
			if _, err := tx.Exec(`UPDATE bot_groups SET name = ?, github_identity = ? WHERE id = ?`, name, identity, id); err != nil {
				return err
			}
			if regrouped || name != g.Name {
				touched = union(union(before, after), left)
			}
			g.Name, g.GitHubIdentity = name, identity
			return nil
		})
	})
	if err != nil {
		return Group{}, nil, err
	}
	return g, touched, nil
}

// TerminalRuns is, for each terminal whose latest run is one of botIDs' runs, that run, oldest first. A roster change
// re-renders their preambles; a run with no terminal (a worker not bound yet) has no session to tell.
func (s *Store) TerminalRuns(botIDs []string) ([]Run, error) {
	if len(botIDs) == 0 {
		return nil, nil
	}
	args := make([]any, len(botIDs))
	for i, id := range botIDs {
		args[i] = id
	}
	rows, err := s.db.Query(`SELECT `+runCols+` FROM bot_runs r WHERE r.terminal != '' AND r.bot_id IN (?`+strings.Repeat(", ?", len(botIDs)-1)+`)
AND r.rowid = (SELECT x.rowid FROM bot_runs x WHERE x.terminal = r.terminal ORDER BY x.created_at DESC, x.rowid DESC LIMIT 1)
ORDER BY r.created_at, r.rowid`, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Run
	for rows.Next() {
		r, err := scanRun(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}
