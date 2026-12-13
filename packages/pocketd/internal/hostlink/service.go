package hostlink

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proto"
)

const IdleExpiry = 30 * 24 * time.Hour

type Config = proto.DirectLinkConfig

type Record struct {
	SourceName, TargetName       string
	ID, SourceID, TargetID, Role string
	Enabled                      bool
	LastUsed                     int64
	Destination                  *proto.DirectDestination
}

type Request struct {
	Verb     string             `json:"verb"`
	TaskID   string             `json:"taskId"`
	Task     *proto.TaskRequest `json:"task,omitempty"`
	Access   string             `json:"access,omitempty"`
	Pack     json.RawMessage    `json:"pack,omitempty"`
	Have     []string           `json:"have,omitempty"`
	Received bool               `json:"received,omitempty"`
}

type Reply struct {
	Error  string           `json:"error,omitempty"`
	Done   bool             `json:"done"`
	Have   []string         `json:"have,omitempty"`
	Pack   json.RawMessage  `json:"pack,omitempty"`
	Result proto.TaskResult `json:"result"`
}

type Service struct {
	Task         func(context.Context, Record, Request) (Reply, error)
	SetPolicy    func(proto.MachinePolicy, string) error
	db           *sql.DB
	home, sshDir string
	feed         *hub.Hub
	mu           sync.Mutex
	next         uint64
	live         map[string]map[uint64]context.CancelFunc
}

func New(db *sql.DB, home, sshDir string) *Service {
	return &Service{db: db, home: home, sshDir: sshDir, feed: hub.New(), live: map[string]map[uint64]context.CancelFunc{}}
}

func ValidID(id string) bool {
	if id == "" || len(id) > 128 || id[0] == '-' {
		return false
	}
	for _, c := range id {
		if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-' || c == '_') {
			return false
		}
	}
	return true
}

func (s *Service) key(id string) string {
	return filepath.Join(s.home, "state", "host-links", id, "key")
}

func (s *Service) Key(ctx context.Context, id string) (string, error) {
	if !ValidID(id) {
		return "", errors.New("invalid link id")
	}
	key := s.key(id)
	if err := os.MkdirAll(filepath.Dir(key), 0700); err != nil {
		return "", err
	}
	if _, err := os.Lstat(key); errors.Is(err, os.ErrNotExist) {
		if out, err := exec.CommandContext(ctx, "ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key).CombinedOutput(); err != nil {
			return "", fmt.Errorf("generate link key: %w: %s", err, out)
		}
	} else if err != nil {
		return "", err
	}
	info, err := os.Lstat(key)
	if err != nil || !info.Mode().IsRegular() || info.Mode().Perm() != 0600 {
		return "", errors.New("link private key must be a regular 0600 file")
	}
	public, err := os.ReadFile(key + ".pub")
	if err != nil {
		return "", err
	}
	value := strings.TrimSpace(string(public))
	if !validPublicKey(value) {
		return "", errors.New("invalid link public key file")
	}
	fields := strings.Fields(value)
	return fields[0] + " " + fields[1], nil
}

func (s *Service) Get(id string) (Record, error) {
	var r Record
	var destination string
	err := s.db.QueryRow(`SELECT id,source_id,target_id,source_name,target_name,role,enabled,last_used,destination FROM host_links WHERE id=?`, id).Scan(&r.ID, &r.SourceID, &r.TargetID, &r.SourceName, &r.TargetName, &r.Role, &r.Enabled, &r.LastUsed, &destination)
	if err == nil && destination != "" {
		err = json.Unmarshal([]byte(destination), &r.Destination)
	}
	return r, err
}

func (s *Service) Save(r Record, who string) error {
	if !ValidID(r.ID) || !ValidID(r.SourceID) || !ValidID(r.TargetID) || r.SourceID == r.TargetID {
		return errors.New("a direct link needs two different hosts")
	}
	b, err := json.Marshal(r.Destination)
	if err != nil {
		return err
	}
	_, err = s.db.Exec(`INSERT INTO host_links(id,source_id,target_id,source_name,target_name,role,enabled,last_used,destination,allowed_by) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled,last_used=excluded.last_used,destination=excluded.destination,source_name=excluded.source_name,target_name=excluded.target_name,allowed_by=excluded.allowed_by`, r.ID, r.SourceID, r.TargetID, r.SourceName, r.TargetName, r.Role, r.Enabled, r.LastUsed, string(b), who)
	return err
}

func (s *Service) Configure(ctx context.Context, c Config, who string) (string, error) {
	if !ValidID(c.ID) || !ValidID(c.SourceID) || !ValidID(c.TargetID) || c.SourceID == c.TargetID {
		return "", errors.New("a direct link needs two different hosts")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	switch c.Action {
	case "key":
		return s.Key(ctx, c.ID)
	case "revoke":
		return "", s.revoke(c.ID, who)
	case "accept", "connect":
		r := Record{ID: c.ID, SourceID: c.SourceID, TargetID: c.TargetID, SourceName: c.SourceName, TargetName: c.TargetName, Enabled: true, LastUsed: time.Now().UnixMilli()}
		if c.Action == "accept" {
			r.Role = "in"
			if !validPublicKey(c.PublicKey) {
				return "", errors.New("invalid link public key")
			}
			if err := s.install(c.ID, c.PublicKey); err != nil {
				return "", err
			}
		} else {
			r.Role, r.Destination = "out", c.Destination
			if err := validDestination(c.Destination); err != nil {
				return "", err
			}
			if _, err := os.Stat(s.key(c.ID)); err != nil {
				return "", err
			}
		}
		if err := s.Save(r, who); err != nil {
			return "", err
		}
		if c.Action == "accept" && c.Policy != nil && s.SetPolicy != nil {
			p := *c.Policy
			p.MachineID = c.SourceID
			return "", s.SetPolicy(p, who)
		}
		return "", nil
	case "policy":
		r, err := s.Get(c.ID)
		if err != nil || r.Role != "in" || r.SourceID != c.SourceID || c.Policy == nil || s.SetPolicy == nil {
			return "", errors.New("no inbound link policy")
		}
		p := *c.Policy
		p.MachineID = r.SourceID
		return "", s.SetPolicy(p, who)
	}
	return "", errors.New("unknown link configuration")
}

func (s *Service) Check(id string) (Record, error) {
	r, err := s.Get(id)
	if err != nil || !r.Enabled || r.LastUsed <= time.Now().Add(-IdleExpiry).UnixMilli() {
		return r, errors.New("The direct link is revoked or expired")
	}
	return r, nil
}

func (s *Service) Handle(ctx context.Context, id string, request Request) (Reply, error) {
	if !ValidID(id) || !ValidID(request.TaskID) || (request.Verb != "start" && request.Verb != "follow" && request.Verb != "cancel") {
		return Reply{}, errors.New("only start, follow and cancel task requests are allowed")
	}
	s.mu.Lock()
	r, err := s.Check(id)
	if err != nil || r.Role != "in" || s.Task == nil {
		s.mu.Unlock()
		return Reply{}, errors.New("The direct link is unavailable")
	}
	ctx, cancel := context.WithCancel(ctx)
	s.next++
	seq := s.next
	if s.live[id] == nil {
		s.live[id] = map[uint64]context.CancelFunc{}
	}
	s.live[id][seq] = cancel
	s.mu.Unlock()
	defer func() { cancel(); s.mu.Lock(); delete(s.live[id], seq); s.mu.Unlock() }()
	log.Printf("host-link: link=%q source=%q caller=%q verb=%q task=%q", id, r.SourceID, requestCaller(request), request.Verb, request.TaskID)
	reply, err := s.Task(ctx, r, request)
	if err == nil {
		var update sql.Result
		update, err = s.db.Exec(`UPDATE host_links SET last_used=? WHERE id=? AND enabled=1`, time.Now().UnixMilli(), id)
		if err == nil {
			var changed int64
			changed, err = update.RowsAffected()
			if err == nil && changed == 0 {
				err = errors.New("The direct link was revoked")
			}
		}
		if err == nil {
			err = s.Publish()
		}
	}
	return reply, err
}

func requestCaller(r Request) string {
	if r.Task != nil {
		return r.Task.Caller
	}
	return ""
}

func (s *Service) Revoke(id, who string) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.revoke(id, who)
}

func (s *Service) revoke(id, who string) error {
	if !ValidID(id) {
		return errors.New("invalid link id")
	}
	if _, err := s.db.Exec(`UPDATE host_links SET enabled=0,allowed_by=? WHERE id=?`, who, id); err != nil {
		return err
	}
	for _, cancel := range s.live[id] {
		cancel()
	}
	log.Printf("host-link: revoke link=%q allowed_by=%q", id, who)
	if err := s.removeKey(id); err != nil {
		return err
	}
	return s.Publish()
}

func (s *Service) Guard(ctx context.Context, id string, run func() error) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if _, err := s.Check(id); err != nil {
		return err
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	return run()
}

func (s *Service) SaveTask(link, task string, value any) error {
	b, err := json.Marshal(value)
	if err != nil {
		return err
	}
	_, err = s.db.Exec(`INSERT INTO host_link_tasks(link_id,task_id,data) VALUES(?,?,?) ON CONFLICT(link_id,task_id) DO UPDATE SET data=excluded.data`, link, task, string(b))
	return err
}

func (s *Service) LoadTask(link, task string, value any) error {
	var b string
	if err := s.db.QueryRow(`SELECT data FROM host_link_tasks WHERE link_id=? AND task_id=?`, link, task).Scan(&b); err != nil {
		return err
	}
	return json.Unmarshal([]byte(b), value)
}

func (s *Service) Records(role string) ([]Record, error) {
	rows, err := s.db.Query(`SELECT id FROM host_links WHERE role=? ORDER BY source_id,target_id`, role)
	if err != nil {
		return nil, err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err = rows.Scan(&id); err != nil {
			break
		}
		ids = append(ids, id)
	}
	if err == nil {
		err = rows.Err()
	}
	rows.Close()
	if err != nil {
		return nil, err
	}
	out := make([]Record, 0, len(ids))
	for _, id := range ids {
		r, err := s.Get(id)
		if err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, nil
}

func (s *Service) Snapshot() (proto.DirectLinkList, error) {
	out := proto.DirectLinkList{Type: "host.links.list", Links: []proto.DirectLink{}}
	for _, role := range []string{"pair", "in", "out"} {
		rs, err := s.Records(role)
		if err != nil {
			return out, err
		}
		for _, r := range rs {
			out.Links = append(out.Links, proto.DirectLink{ID: r.ID, SourceID: r.SourceID, TargetID: r.TargetID, Enabled: r.Enabled && r.LastUsed > time.Now().Add(-IdleExpiry).UnixMilli(), LastUsed: r.LastUsed})
		}
	}
	return out, nil
}

func (s *Service) Merge(target string, list proto.DirectLinkList) {
	for _, link := range list.Links {
		r, err := s.Get(link.ID)
		if err != nil || r.Role != "pair" || r.TargetID != target || r.TargetID != link.TargetID || r.SourceID != link.SourceID {
			continue
		}
		if _, err := s.db.Exec(`UPDATE host_links SET enabled=?,last_used=? WHERE id=?`, link.Enabled, link.LastUsed, r.ID); err != nil {
			log.Printf("host-link: status %q: %v", r.ID, err)
		}
	}
	_ = s.Publish()
}

func (s *Service) Publish() error {
	list, err := s.Snapshot()
	if err == nil {
		s.feed.Publish(list)
	}
	return err
}
func (s *Service) Subscribe() (<-chan []byte, func()) { return s.feed.Subscribe() }
