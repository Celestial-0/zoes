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
	"strings"
	"time"
)

// MaxShipment bounds the bytes of the files a Shipment carries: a bot's folder is notes, not a repository.
const MaxShipment = 32 << 20

// Shipment is what a host needs to run a bot of another computer: the bot, its folder's files (slash paths), the
// skills its owner approved (name -> sha256), its facts and its connectors, whose secrets travel beside it, never in it.
// Project is the name of the bot's project, since project ids are each computer's own; Bot.Project is the sender's.
type Shipment struct {
	Bot        Bot               `json:"bot"`
	Project    string            `json:"project,omitempty"`
	Files      map[string][]byte `json:"files"`
	Skills     map[string]string `json:"skills,omitempty"`
	Facts      []Fact            `json:"facts,omitempty"`
	Connectors []Connector       `json:"connectors,omitempty"`
}

// Ship is bot id as a host runs it. Its folder's symlinks and anything but regular files stay behind.
func (s *Store) Ship(id string) (Shipment, error) {
	b, err := s.Bot(id)
	if err != nil {
		return Shipment{}, err
	}
	if _, _, err := s.Memory(id); err != nil {
		return Shipment{}, err
	}
	files, err := folderFiles(s.Dir(id))
	if err != nil {
		return Shipment{}, err
	}
	shas, err := approvedShas(s.db, id)
	if err != nil {
		return Shipment{}, err
	}
	kept, err := facts(s.db, id, `state != '`+FactArchived+`'`)
	if err != nil {
		return Shipment{}, err
	}
	cs, err := s.Connectors(id)
	if err != nil {
		return Shipment{}, err
	}
	return Shipment{Bot: b, Files: files, Skills: shas, Facts: kept, Connectors: cs}, nil
}

func folderFiles(dir string) (map[string][]byte, error) {
	files, total := map[string][]byte{}, 0
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil || !d.Type().IsRegular() {
			return err
		}
		rel, err := filepath.Rel(dir, p)
		if err != nil {
			return err
		}
		body, err := readPlainUpTo(dir, rel, int64(MaxShipment-total))
		if errors.Is(err, errTooLarge) {
			return fmt.Errorf("the bot's folder holds more than %d MB", MaxShipment>>20)
		}
		if err != nil {
			return err
		}
		total += len(body)
		files[filepath.ToSlash(rel)] = body
		return nil
	})
	if errors.Is(err, fs.ErrNotExist) {
		return files, nil
	}
	return files, err
}

// Receive keeps sh as the copy this host runs for computer from: the bot under its own id, marked as from's (so
// Bots, BotByName and every wake leave it alone), its folder's files over those here, its approvals, facts and
// connectors as sent, in project (this host's project id, "" for none). A host's own bot of that id is never overwritten.
func (s *Store) Receive(sh Shipment, from, project string) error {
	if from == "" {
		return errors.New("a shipped bot names the computer it comes from")
	}
	b := sh.Bot
	b.Host, b.Project, b.RunsOn, b.RemoteHome, b.Terminal, b.Paused = from, project, "", "", "", false
	// The sender's project ids mean nothing here: the copy works in project only.
	b.Projects = nil
	b = withProjects(b)
	// A pocketd before new work settings ships none.
	b.NewWork = cmp.Or(b.NewWork, NewWorkAsk)
	if !strings.HasPrefix(b.ID, "bot_") || strings.ContainsAny(b.ID, `/\.`) {
		return ErrUnknown
	}
	if err := checkBot(b); err != nil {
		return err
	}
	for p := range sh.Files {
		if !localPath(p) {
			return fmt.Errorf("%q is no file of a bot's folder", p)
		}
	}
	for _, c := range sh.Connectors {
		if err := CheckConnector(c); err != nil {
			return err
		}
	}
	return s.change(func() error {
		old, err := s.Bot(b.ID)
		switch {
		case err == nil && old.Host == "":
			return fmt.Errorf("%s is this host's own bot", b.ID)
		case err == nil && old.Harness() == b.Harness():
			// Its Home chat here goes on; one on another harness ends, as a switch here would.
			b.Terminal = old.Terminal
		case err != nil && !errors.Is(err, ErrUnknown):
			return err
		}
		dir := s.Dir(b.ID)
		for _, sub := range []string{"memory", "skills"} {
			if err := os.MkdirAll(filepath.Join(dir, sub), 0o700); err != nil {
				return err
			}
		}
		var staged []stagedFile
		var drops []string
		discard := func() {
			for _, d := range drops {
				os.RemoveAll(d)
			}
		}
		for p, body := range sh.Files {
			f, drop, err := stageFile(dir, filepath.FromSlash(p), body)
			if drop != "" {
				drops = append(drops, drop)
			}
			if err != nil {
				discard()
				return err
			}
			staged = append(staged, f)
		}
		var body string
		err = s.inTx(func(tx *sql.Tx) error {
			if errors.Is(err, ErrUnknown) {
				if err := insertBot(tx, &b); err != nil {
					return err
				}
			}
			if _, err := tx.Exec(`UPDATE bots SET name = ?, host = ?, project_id = ?, template = ?, template_key = ?, model = ?, effort = ?, tools = ?, disallowed_tools = ?, access = ?,
				github_identity = ?, avatar = ?, paused = 0, first_run = ?, agent = ?, workers = ?, terminal = ?, new_work = ?, keep_to = ?, tickets = ?, memory_adopted = 1 WHERE id = ?`,
				b.Name, b.Host, null(b.Project), b.Template, b.TemplateKey, null(b.Model), b.Effort, nullList(b.Tools), jsonList(b.DisallowedTools), b.Access,
				null(b.GitHubIdentity), b.Avatar, b.FirstRun, b.Agent, nullList(b.Workers), b.Terminal, b.NewWork, jsonList(b.KeepTo), b.Tickets, b.ID); err != nil {
				return err
			}
			if err := setProjects(tx, b.ID, b.Projects); err != nil {
				return err
			}
			for _, q := range []string{`DELETE FROM bot_skills WHERE bot_id = ?`, `DELETE FROM bot_memory WHERE bot_id = ?`, `DELETE FROM bot_connectors WHERE bot_id = ?`, `DELETE FROM bot_allow WHERE bot_id = ?`} {
				if _, err := tx.Exec(q, b.ID); err != nil {
					return err
				}
			}
			if err := setAllow(tx, b.ID, nil, b.Allow, b.CreatedAt); err != nil {
				return err
			}
			for name, sha := range sh.Skills {
				if err := approve(tx, b.ID, name, sha, b.CreatedAt); err != nil {
					return err
				}
			}
			for _, f := range sh.Facts {
				if err := putFact(tx, b.ID, f); err != nil {
					return err
				}
			}
			for i, c := range sh.Connectors {
				if _, err := tx.Exec(`INSERT INTO bot_connectors (bot_id, name, config, position) VALUES (?, ?, ?, ?)`, b.ID, c.Name, string(c.Config), i); err != nil {
					return err
				}
			}
			body, err = renderMemory(tx, b.ID)
			return err
		})
		if err != nil {
			discard()
			return err
		}
		for _, f := range staged {
			if err := f.show(); err != nil {
				return err
			}
		}
		return replaceFile(dir, "MEMORY.md", []byte(body))
	})
}

// localPath says p is a slash path inside a folder: relative, with no "..", and no symlink can be named by it.
func localPath(p string) bool {
	return p != "" && filepath.IsLocal(filepath.FromSlash(p)) && !strings.Contains(p, `\`)
}

// ConflictSuffix ends the name a file the host changed is kept under when the owner changed the same file here since it
// was sent: the owner's stays where it is.
const ConflictSuffix = ".host"

// TakeBack keeps what a run on another host changed in bot id's folder and memory: each file whose revision there is
// not the one sent (sent: path -> revision) and that the owner hasn't changed here since, each fact made there (one this bot has had, whatever its owner did with
// it since, stays as it is here), and the end of its first-run setup. MEMORY.md is pocketd's to write, so it comes
// back as facts. A file the host lost stays here: nothing is deleted. It gives the files taken back.
func (s *Store) TakeBack(id string, sent map[string]string, back Shipment) ([]string, error) {
	b, err := s.Bot(id)
	if err != nil {
		return nil, err
	}
	var taken []string
	dir := s.Dir(id)
	for p, body := range back.Files {
		if !localPath(p) {
			return taken, fmt.Errorf("%q is no file of a bot's folder", p)
		}
		if p == "MEMORY.md" || sent[p] == Revision(body) {
			continue
		}
		at := p
		if mine, err := readPlain(dir, filepath.FromSlash(p)); err == nil && Revision(mine) != sent[p] && Revision(mine) != Revision(body) {
			at = p + ConflictSuffix
		}
		if err := s.change(func() error { return replaceFile(dir, filepath.FromSlash(at), body) }); err != nil {
			return taken, err
		}
		taken = append(taken, at)
	}
	if err := s.keepFacts(id, back.Facts); err != nil {
		return taken, err
	}
	if b.FirstRun && !back.Bot.FirstRun {
		if err := s.EndFirstRun(id); err != nil {
			return taken, err
		}
	}
	return taken, nil
}

// keepFacts adds each fact a run made elsewhere to bot id's memory under its own id, unless this bot has had it, and
// rewrites MEMORY.md once.
func (s *Store) keepFacts(id string, fs []Fact) error {
	if len(fs) == 0 {
		return nil
	}
	return s.memoryChange(id, time.Now().UnixMilli(), func(tx *sql.Tx) (bool, error) {
		for _, f := range fs {
			if _, err := FactText(f.Text); err != nil || f.State == FactArchived {
				continue
			}
			var had bool
			if err := tx.QueryRow(`SELECT EXISTS (SELECT 1 FROM bot_memory WHERE id = ?1) OR EXISTS (SELECT 1 FROM bot_memory_history WHERE fact_id = ?1)`, f.ID).Scan(&had); err != nil {
				return false, err
			}
			if had {
				continue
			}
			if err := putFact(tx, id, f); err != nil {
				return false, err
			}
			if err := record(tx, id, f.ID, ChangeAdded, ActorBot, nil, &f, f.CreatedAt); err != nil {
				return false, err
			}
		}
		return true, nil
	})
}

// SetShipped records revs (Revisions of the files a host last held) as bot id's baseline for TakeBack.
func (s *Store) SetShipped(id string, revs map[string]string) error {
	raw, err := json.Marshal(revs)
	if err != nil {
		return err
	}
	return updateOne(s.db, `UPDATE bots SET shipped = ? WHERE id = ?`, string(raw), id)
}

// Shipped is the baseline SetShipped kept for bot id; none when it was never shipped.
func (s *Store) Shipped(id string) (map[string]string, error) {
	var raw string
	if err := s.db.QueryRow(`SELECT shipped FROM bots WHERE id = ?`, id).Scan(&raw); err != nil {
		return nil, err
	}
	var revs map[string]string
	return revs, json.Unmarshal([]byte(raw), &revs)
}

// Revisions are the revisions of files, by path.
func Revisions(files map[string][]byte) map[string]string {
	out := make(map[string]string, len(files))
	for p, body := range files {
		out[p] = Revision(body)
	}
	return out
}
