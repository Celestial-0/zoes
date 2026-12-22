package machinepolicy

import (
	"context"
	"database/sql"
	"errors"
	"log"
	"sync"

	"pocketd/internal/broker"
	"pocketd/internal/hub"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

type Service struct {
	OnAlways func(string, proto.MachineRequest)
	db       *sql.DB
	broker   *broker.Broker
	mu       sync.Mutex
	clients  int
	gone     chan struct{}
	feed     *hub.Hub
}

func New(db *sql.DB, b *broker.Broker) *Service {
	return &Service{db: db, broker: b, feed: hub.New(), gone: make(chan struct{})}
}

func (s *Service) Client() func() {
	s.mu.Lock()
	if s.clients == 0 {
		s.gone = make(chan struct{})
	}
	s.clients++
	s.mu.Unlock()
	return func() {
		s.mu.Lock()
		defer s.mu.Unlock()
		s.clients--
		if s.clients == 0 {
			close(s.gone)
		}
	}
}

func (s *Service) Subscribe() (<-chan []byte, func()) { return s.feed.Subscribe() }

func (s *Service) Get(id string) (proto.MachinePolicy, error) {
	p := proto.MachinePolicy{MachineID: id, AgentsFromOthers: "ask", HighestAccess: "ask"}
	if id == "" {
		p.AgentsFromOthers = "nothing"
	}
	err := s.db.QueryRow(`SELECT agents_from_others, highest_access FROM machine_policy WHERE machine_id=?`, id).Scan(&p.AgentsFromOthers, &p.HighestAccess)
	if errors.Is(err, sql.ErrNoRows) {
		err = nil
	}
	return p, err
}

func (s *Service) Set(p proto.MachinePolicy, who string) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if _, err = tx.Exec(`INSERT INTO machine_policy(machine_id,agents_from_others,highest_access,allowed_by) VALUES(?,?,?,?) ON CONFLICT(machine_id) DO UPDATE SET agents_from_others=excluded.agents_from_others,highest_access=excluded.highest_access,allowed_by=excluded.allowed_by`, p.MachineID, p.AgentsFromOthers, p.HighestAccess, who); err != nil {
		return err
	}
	if _, err = tx.Exec(`DELETE FROM machine_grants WHERE machine_id=?`, p.MachineID); err != nil {
		return err
	}
	if err = tx.Commit(); err == nil {
		list, readErr := s.List()
		if readErr != nil {
			return readErr
		}
		s.feed.Publish(list)
	}
	return err
}

func (s *Service) List() (proto.MachinePolicyList, error) {
	rows, err := s.db.Query(`SELECT machine_id,agents_from_others,highest_access FROM machine_policy ORDER BY machine_id`)
	if err != nil {
		return proto.MachinePolicyList{}, err
	}
	defer rows.Close()
	var policies []proto.MachinePolicy
	for rows.Next() {
		var p proto.MachinePolicy
		if err := rows.Scan(&p.MachineID, &p.AgentsFromOthers, &p.HighestAccess); err != nil {
			return proto.MachinePolicyList{}, err
		}
		policies = append(policies, p)
	}
	return proto.NewMachinePolicyList(policies), rows.Err()
}

func Ceiling(highest, caller string) string {
	if caller == "" || caller == "settings" {
		caller = "ask"
	}
	if orch.Broader(caller, highest) {
		return highest
	}
	return caller
}

func (s *Service) Authorize(ctx context.Context, r proto.MachineRequest, caller string) (string, error) {
	return s.authorize(ctx, r, caller, nil)
}
func (s *Service) AuthorizeBy(ctx context.Context, r proto.MachineRequest, caller string) (string, string, error) {
	var who string
	access, err := s.authorize(ctx, r, caller, &who)
	return access, who, err
}
func (s *Service) authorize(ctx context.Context, r proto.MachineRequest, caller string, who *string) (string, error) {
	p, err := s.Get(r.MachineID)
	if err != nil {
		return "", err
	}
	access := Ceiling(p.HighestAccess, r.Access)
	r.Access = access
	allowedBy := ""
	defer func() {
		if who != nil {
			*who = allowedBy
		}
		log.Printf("machine-policy: action=%q machine=%q asked_by=%q allowed_by=%q", r.Action, r.MachineID, caller, allowedBy)
	}()
	forced := r.Action == "link" || r.Action == "unlink"
	if !forced {
		if p.AgentsFromOthers == "nothing" {
			return "", &orch.Failure{Code: orch.CodeForbidden, Message: "That machine isn't available to agents"}
		}
		if p.AgentsFromOthers == "run" && r.Action != "send" {
			err = s.db.QueryRow(`SELECT allowed_by FROM machine_policy WHERE machine_id=?`, r.MachineID).Scan(&allowedBy)
			return access, err
		}
		// A project's Always is for running there. Using the machine's devices is asked for by itself.
		if r.Action != "send" && r.Action != "device" {
			var who string
			err = s.db.QueryRow(`SELECT allowed_by FROM machine_grants WHERE machine_id=? AND project_id=?`, r.MachineID, r.ProjectID).Scan(&who)
			if err == nil {
				allowedBy = who
				return access, nil
			}
			if !errors.Is(err, sql.ErrNoRows) {
				return "", err
			}
		}
	}
	s.mu.Lock()
	clients, gone := s.clients, s.gone
	s.mu.Unlock()
	if clients == 0 {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "Open this chat in a Zoes client that supports machine permission cards"}
	}
	options := []proto.PermissionOption(nil)
	// Always would let this project's agents run there, so only a card about that offers it.
	once := forced || r.Action == "send" || r.Action == "device" || r.ProjectID == ""
	if !once {
		options = []proto.PermissionOption{{ID: "always", Label: "Always for " + r.ProjectName}}
	}
	cardCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	go func() {
		select {
		case <-gone:
			cancel()
		case <-cardCtx.Done():
		}
	}()
	answer := s.broker.Ask(cardCtx, proto.PermissionRequest{AgentID: caller, ToolName: "Machine", Machine: &r, Detail: proto.ToolDetail{Kind: "other", Name: "Machine"}, Options: options}, "machine:"+caller)
	if answer.Who == "" || answer.Decision != "allow" {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "Machine request denied"}
	}
	if answer.Option == "always" {
		if once {
			return "", &orch.Failure{Code: orch.CodeForbidden, Message: "This request needs a one-time approval"}
		}
		_, err = s.db.Exec(`INSERT INTO machine_grants(machine_id,project_id,allowed_by) VALUES(?,?,?) ON CONFLICT(machine_id,project_id) DO UPDATE SET allowed_by=excluded.allowed_by`, r.MachineID, r.ProjectID, answer.Who)
		if err != nil {
			return "", err
		}
	}
	// A policy changed while the card was open still applies.
	p, err = s.Get(r.MachineID)
	if err != nil {
		return "", err
	}
	if !forced && p.AgentsFromOthers == "nothing" {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "That machine isn't available to agents"}
	}
	if answer.Option == "always" && s.OnAlways != nil {
		s.OnAlways(caller, r)
	}
	allowedBy = answer.Who
	return Ceiling(p.HighestAccess, access), nil
}

func (s *Service) HasClient() bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.clients > 0
}
