package sharework

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"sync"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proto"
	"pocketd/internal/sysstat"
)

type Service struct {
	readMu   sync.Mutex
	readings map[string][]sysstat.Stats
	bridge   bridge
	OnSet    func(proto.MachineTasks)
	db       *sql.DB
	mu       sync.Mutex
	feed     *hub.Hub
}

func New(db *sql.DB) *Service                         { return &Service{db: db, feed: hub.New()} }
func (s *Service) Subscribe() (<-chan []byte, func()) { return s.feed.Subscribe() }

func (s *Service) Get(id string, total uint64) (proto.MachineTasks, error) {
	p := proto.MachineTasks{MachineID: id, Limit: DefaultLimit(total)}
	err := s.db.QueryRow(`SELECT agent_limit,through_mac FROM machine_tasks WHERE machine_id=?`, id).Scan(&p.Limit, &p.ThroughMac)
	if errors.Is(err, sql.ErrNoRows) {
		err = nil
	}
	return p, err
}
func (s *Service) Set(p proto.MachineTasks, who string) error {
	if p.Limit < 1 || p.Limit > 32 || p.MachineID == "" && p.ThroughMac {
		return errors.New("invalid task settings")
	}
	_, err := s.db.Exec(`INSERT INTO machine_tasks(machine_id,agent_limit,through_mac,allowed_by) VALUES(?,?,?,?) ON CONFLICT(machine_id) DO UPDATE SET agent_limit=excluded.agent_limit,through_mac=excluded.through_mac,allowed_by=excluded.allowed_by`, p.MachineID, p.Limit, p.ThroughMac, who)
	if err == nil {
		if s.OnSet != nil {
			s.OnSet(p)
		}
		s.feed.Publish(proto.MachineTasksList{Type: "machine.tasks.list", Items: []proto.MachineTasks{p}})
	}
	return err
}

// ErrNoMachine is a task no Machine can take, now or after the ones busy finish.
var ErrNoMachine = errors.New("No machine can take this task")

func (s *Service) Reserve(id, requested, caller string, machines []Machine) (string, bool, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	var machine sql.NullString
	var state string
	err := s.db.QueryRow(`SELECT machine_id,state FROM task_placements WHERE id=?`, id).Scan(&machine, &state)
	if err == nil && state == "done" {
		return "", false, errors.New("The task was cancelled or already finished")
	}
	if err == nil && state != "queued" {
		return machine.String, true, nil
	}
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return "", false, err
	}
	if _, err = s.db.Exec(`INSERT INTO task_placements(id,requested,caller,ord) VALUES(?,?,?,(SELECT COALESCE(MAX(ord),0)+1 FROM task_placements)) ON CONFLICT(id) DO NOTHING`, id, requested, caller); err != nil {
		return "", false, err
	}
	var first string
	if err = s.db.QueryRow(`SELECT id FROM task_placements WHERE state='queued' ORDER BY ord LIMIT 1`).Scan(&first); err != nil {
		return "", false, err
	}
	if first != id {
		return "", false, nil
	}
	counts, err := s.placed()
	if err != nil {
		return "", false, err
	}
	candidates := append([]Machine(nil), machines...)
	for i := range candidates {
		m := &candidates[i]
		m.Running += counts[m.ID]
		m.Reserved += counts[m.ID]
		if requested != "auto" && m.ID != requested {
			m.Online = false
		}
	}
	selected, ok := Place(candidates, caller)
	if !ok {
		possible := false
		for _, m := range candidates {
			possible = possible || m.eligible()
		}
		if !possible {
			_, err = s.db.Exec(`DELETE FROM task_placements WHERE id=?`, id)
			return "", false, errors.Join(ErrNoMachine, err)
		}
		return "", false, nil
	}
	_, err = s.db.Exec(`UPDATE task_placements SET machine_id=?,state='placed' WHERE id=?`, selected, id)
	return selected, err == nil, err
}

// placed counts the tasks placed on each Machine, by id.
func (s *Service) placed() (map[string]int, error) {
	rows, err := s.db.Query(`SELECT machine_id,COUNT(*) FROM task_placements WHERE state='placed' GROUP BY machine_id`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	counts := map[string]int{}
	for rows.Next() {
		var key string
		var count int
		if err = rows.Scan(&key, &count); err != nil {
			return nil, err
		}
		counts[key] = count
	}
	return counts, rows.Err()
}

// WithPlaced adds the tasks already placed on each Machine to its running and reserved counts, as Reserve sees them.
func (s *Service) WithPlaced(machines []Machine) ([]Machine, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	counts, err := s.placed()
	if err != nil {
		return nil, err
	}
	out := append([]Machine(nil), machines...)
	for i := range out {
		out[i].Running += counts[out[i].ID]
		out[i].Reserved += counts[out[i].ID]
	}
	return out, nil
}

func (s *Service) Acquire(ctx context.Context, id, requested, caller string, read func(context.Context) ([]Machine, error)) (string, error) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		ms, err := read(ctx)
		if err != nil {
			return "", err
		}
		selected, ok, err := s.Reserve(id, requested, caller, ms)
		if err != nil || ok {
			return selected, err
		}
		select {
		case <-ctx.Done():
			return "", ctx.Err()
		case <-ticker.C:
		}
	}
}
func (s *Service) Release(id string) error {
	_, err := s.db.Exec(`UPDATE task_placements SET state='done' WHERE id=?`, id)
	return err
}
func (s *Service) Save(id string, value any) error {
	b, err := json.Marshal(value)
	if err != nil {
		return err
	}
	_, err = s.db.Exec(`UPDATE task_placements SET transfer=? WHERE id=?`, string(b), id)
	return err
}
func (s *Service) Load(id string, value any) error {
	var b string
	if err := s.db.QueryRow(`SELECT transfer FROM task_placements WHERE id=?`, id).Scan(&b); err != nil {
		return err
	}
	return json.Unmarshal([]byte(b), value)
}

func (s *Service) Unreserved(machine string, agents []proto.AgentSummary) (int, error) {
	rows, err := s.db.Query(`SELECT json_extract(transfer,'$.Placed.Path'),json_extract(transfer,'$.ChildID') FROM task_placements WHERE machine_id=? AND state='placed'`, machine)
	if err != nil {
		return 0, err
	}
	paths := map[string]bool{}
	children := map[string]bool{}
	for rows.Next() {
		var p, child sql.NullString
		if err = rows.Scan(&p, &child); err != nil {
			break
		}
		if p.Valid {
			paths[p.String] = true
		}
		if child.Valid && child.String != "" {
			children[child.String] = true
		}
	}
	if rowErr := rows.Err(); err == nil {
		err = rowErr
	}
	rows.Close()
	if err != nil {
		return 0, err
	}
	running := 0
	for _, a := range agents {
		if (a.Status == "working" || a.Status == "needsYou") && !paths[a.Cwd] && !children[a.ID] {
			running++
		}
	}
	return running, nil
}

func (s *Service) Waiting(id string) bool {
	var state string
	return s.db.QueryRow(`SELECT state FROM task_placements WHERE id=?`, id).Scan(&state) == nil && state == "queued"
}

func (s *Service) Configured(id string) bool {
	var n int
	return s.db.QueryRow(`SELECT COUNT(*) FROM machine_tasks WHERE machine_id=?`, id).Scan(&n) == nil && n > 0
}

// ReconcileRelays runs before host links start; no relayed request survives a restart.
func (s *Service) ReconcileRelays() error {
	_, err := s.db.Exec(`UPDATE task_placements SET state='done' WHERE id GLOB 'through-*' AND state IN ('queued','placed')`)
	return err
}

func (s *Service) LoadChild(child string, value any) error {
	var b string
	if err := s.db.QueryRow(`SELECT transfer FROM task_placements WHERE json_extract(transfer,'$.ChildID')=? ORDER BY ord DESC LIMIT 1`, child).Scan(&b); err != nil {
		return err
	}
	return json.Unmarshal([]byte(b), value)
}
