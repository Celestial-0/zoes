package machinepolicy

import (
	"bytes"
	"context"
	"database/sql"
	"errors"
	"log"
	"pocketd/internal/broker"
	"pocketd/internal/hub"
	"pocketd/internal/proto"
	"pocketd/internal/statedb"
	"runtime"
	"strings"
	"testing"
)

func fixture(t *testing.T) *Service {
	t.Helper()
	db, err := statedb.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	_, err = db.Exec(`INSERT INTO projects(id,path,position) VALUES ('p','/p',0)`)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`INSERT INTO hosts(id,name,target,position) VALUES('vps','vps','{}',0)`); err != nil {
		t.Fatal(err)
	}
	b := broker.New(hub.New())
	return New(db, b)
}
func TestExistingHostsStartAtAskAndThisMachineStartsAtNothing(t *testing.T) {
	s := fixture(t)
	for id, want := range map[string]string{"vps": "ask", "": "nothing"} {
		p, err := s.Get(id)
		if err != nil || p.AgentsFromOthers != want || p.HighestAccess != "ask" {
			t.Fatalf("%+v %v", p, err)
		}
	}
}
func TestAskWithoutACardClientRefuses(t *testing.T) {
	s := fixture(t)
	_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", MachineName: "vps", Action: "run", ProjectID: "p", Access: "full"}, "a")
	if err == nil {
		t.Fatal("allowed without a client")
	}
}
func TestTasksNeverExceedTheMachineOrCallerAccess(t *testing.T) {
	for _, tc := range []struct{ machine, caller, want string }{{"ask", "full", "ask"}, {"edits", "full", "edits"}, {"full", "auto", "auto"}, {"auto", "edits", "edits"}, {"ask", "settings", "ask"}} {
		if got := Ceiling(tc.machine, tc.caller); got != tc.want {
			t.Fatalf("%+v: %s", tc, got)
		}
	}
}
func TestDenyAndAllowOnceDoNotGrantTheProjectAndAlwaysDoes(t *testing.T) {
	for _, decision := range []string{"deny", "allow", "always"} {
		t.Run(decision, func(t *testing.T) {
			s := fixture(t)
			stop := s.Client()
			defer stop()
			done := make(chan error, 1)
			go func() {
				_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", MachineName: "vps", Action: "run", ProjectID: "p", Access: "full"}, "a")
				done <- err
			}()
			for len(s.broker.Open()) == 0 {
				runtime.Gosched()
			}
			r := s.broker.Open()[0]
			answer := broker.Answer{Decision: decision, Who: "owner"}
			if decision == "always" {
				answer = broker.Answer{Decision: "allow", Option: "always", Who: "owner"}
			}
			s.broker.Resolve(r.RequestID, answer)
			err := <-done
			if (err != nil) != (decision == "deny") {
				t.Fatalf("%s: %v", decision, err)
			}
			granted, err := s.granted("vps", "p")
			if err != nil || granted != (decision == "always") {
				t.Fatalf("grant %v %v", granted, err)
			}
			other, _ := s.granted("vps", "other")
			if other {
				t.Fatal("grant escaped project")
			}
		})
	}
}

func TestAProjectsAlwaysToRunDoesNotLetItsAgentsUseTheMachinesDevices(t *testing.T) {
	s := fixture(t)
	stop := s.Client()
	defer stop()
	if _, err := s.db.Exec(`INSERT INTO machine_grants(machine_id,project_id,allowed_by) VALUES('vps','p','owner')`); err != nil {
		t.Fatal(err)
	}
	ask := func(action string) chan error {
		done := make(chan error, 1)
		go func() {
			_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", MachineName: "vps", Action: action, ProjectID: "p", ProjectName: "P", Access: "full"}, "a")
			done <- err
		}()
		return done
	}
	if err := <-ask("run"); err != nil || len(s.broker.Open()) != 0 {
		t.Fatalf("a granted run asked: %v", err)
	}
	done := ask("device")
	for len(s.broker.Open()) == 0 {
		select {
		case err := <-done:
			t.Fatalf("the devices were used with no card: %v", err)
		default:
			runtime.Gosched()
		}
	}
	r := s.broker.Open()[0]
	if len(r.Options) != 0 {
		t.Fatalf("the card offers %+v", r.Options)
	}
	s.broker.Resolve(r.RequestID, broker.Answer{Decision: "allow", Who: "owner"})
	if err := <-done; err != nil {
		t.Fatal(err)
	}
}

func TestLinkAndUnlinkAlwaysAskEvenWhenTasksRunOrNothingIsVisible(t *testing.T) {
	for _, policy := range []string{"run", "nothing"} {
		for _, action := range []string{"link", "unlink"} {
			s := fixture(t)
			if err := s.Set(proto.MachinePolicy{MachineID: "vps", AgentsFromOthers: policy, HighestAccess: "full"}, "user-1"); err != nil {
				t.Fatal(err)
			}
			stop := s.Client()
			asked := false
			s.broker.OnAsk = func(r proto.PermissionRequest) {
				asked = true
				s.broker.Resolve(r.RequestID, broker.Answer{Decision: "deny", Who: "owner"})
			}
			_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", MachineName: "Recorded name", Action: action, Access: "full"}, "caller")
			stop()
			if !asked || err == nil {
				t.Fatalf("%s %s: asked=%v err=%v", policy, action, asked, err)
			}
		}
	}
}
func TestPolicyChangesRevokeTheProjectsAlwaysGrant(t *testing.T) {
	s := fixture(t)
	stop := s.Client()
	defer stop()
	s.broker.OnAsk = func(r proto.PermissionRequest) {
		s.broker.Resolve(r.RequestID, broker.Answer{Decision: "allow", Option: "always", Who: "user-1"})
	}
	_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", Action: "run", ProjectID: "p", Access: "full"}, "caller")
	if err != nil {
		t.Fatal(err)
	}
	if err = s.Set(proto.MachinePolicy{MachineID: "vps", AgentsFromOthers: "ask", HighestAccess: "full"}, "user-1"); err != nil {
		t.Fatal(err)
	}
	granted, err := s.granted("vps", "p")
	if granted || err != nil {
		t.Fatalf("%v %v", granted, err)
	}
}
func TestEveryRequestLogsWhoAskedAndWhoAllowed(t *testing.T) {
	var out bytes.Buffer
	old := log.Writer()
	log.SetOutput(&out)
	defer log.SetOutput(old)
	s := fixture(t)
	stop := s.Client()
	defer stop()
	s.broker.OnAsk = func(r proto.PermissionRequest) {
		s.broker.Resolve(r.RequestID, broker.Answer{Decision: "allow", Who: "user-1"})
	}
	_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", Action: "run", Access: "ask"}, "caller-1")
	if err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{`action="run"`, `machine="vps"`, `asked_by="caller-1"`, `allowed_by="user-1"`} {
		if !strings.Contains(out.String(), want) {
			t.Fatalf("%q lacks %q", out.String(), want)
		}
	}
}
func TestPolicyAndGrantsSurviveReopeningAndHostRemovalForgetsThem(t *testing.T) {
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	s := New(db, broker.New(hub.New()))
	for _, query := range []string{`INSERT INTO projects(id,path,position) VALUES('p','/p',0)`, `INSERT INTO hosts(id,name,target,position) VALUES('vps','vps','{}',0)`} {
		if _, err := db.Exec(query); err != nil {
			t.Fatal(err)
		}
	}
	p := proto.MachinePolicy{MachineID: "vps", AgentsFromOthers: "ask", HighestAccess: "edits"}
	if err := s.Set(p, "user-1"); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`INSERT INTO machine_grants(machine_id,project_id,allowed_by) VALUES('vps','p','user-1')`); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	db, err = statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	reopened := New(db, s.broker)
	got, err := reopened.Get("vps")
	if err != nil || got != p {
		t.Fatalf("%+v %v", got, err)
	}
	granted, err := reopened.granted("vps", "p")
	if !granted || err != nil {
		t.Fatalf("%v %v", granted, err)
	}
	if _, err := db.Exec(`DELETE FROM hosts WHERE id='vps'`); err != nil {
		t.Fatal(err)
	}
	granted, err = reopened.granted("vps", "p")
	if granted || err != nil {
		t.Fatalf("%v %v", granted, err)
	}
}

func TestLosingTheLastCardClientRefusesThePendingTool(t *testing.T) {
	s := fixture(t)
	stop := s.Client()
	s.broker.OnAsk = func(proto.PermissionRequest) { stop() }
	_, err := s.Authorize(t.Context(), proto.MachineRequest{MachineID: "vps", Action: "run", Access: "ask"}, "caller")
	if err == nil {
		t.Fatal("request survived losing its client")
	}
	if len(s.broker.Open()) != 0 {
		t.Fatal("card stayed open")
	}
}

func TestAlwaysAllowsOnlyItsProjectWithoutAnotherClient(t *testing.T) {
	s := fixture(t)
	stop := s.Client()
	s.broker.OnAsk = func(r proto.PermissionRequest) {
		s.broker.Resolve(r.RequestID, broker.Answer{Decision: "allow", Option: "always", Who: "user-1"})
	}
	request := proto.MachineRequest{MachineID: "vps", ProjectID: "p", Action: "run", Access: "full"}
	if _, err := s.Authorize(t.Context(), request, "caller"); err != nil {
		t.Fatal(err)
	}
	stop()
	if _, err := s.Authorize(t.Context(), request, "another-caller"); err != nil {
		t.Fatal(err)
	}
	request.ProjectID = "other"
	if _, err := s.Authorize(t.Context(), request, "caller"); err == nil {
		t.Fatal("grant escaped its project")
	}
}

func (s *Service) granted(machine, project string) (bool, error) {
	var who string
	err := s.db.QueryRow(`SELECT allowed_by FROM machine_grants WHERE machine_id=? AND project_id=?`, machine, project).Scan(&who)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	return err == nil, err
}

func TestAHostRemovedWhileItsCardIsOpenCannotLeaveAnAlwaysGrant(t *testing.T) {
	s := fixture(t)
	stop := s.Client()
	defer stop()
	s.broker.OnAsk = func(r proto.PermissionRequest) {
		if _, err := s.db.Exec(`DELETE FROM hosts WHERE id='vps'`); err != nil {
			t.Error(err)
		}
		s.broker.Resolve(r.RequestID, broker.Answer{Decision: "allow", Option: "always", Who: "user-1"})
	}
	_, err := s.Authorize(t.Context(), proto.MachineRequest{MachineID: "vps", ProjectID: "p", Action: "run", Access: "ask"}, "caller")
	granted, grantErr := s.granted("vps", "p")
	if err == nil || granted || grantErr != nil {
		t.Fatalf("authorized=%v granted=%v error=%v", err, granted, grantErr)
	}
}

func TestALargeBundleAsksEvenWhenTheMachineAllowsTasks(t *testing.T) {
	s := fixture(t)
	if err := s.Set(proto.MachinePolicy{MachineID: "vps", AgentsFromOthers: "run", HighestAccess: "full"}, "owner"); err != nil {
		t.Fatal(err)
	}
	stop := s.Client()
	defer stop()
	done := make(chan error, 1)
	go func() {
		_, err := s.Authorize(context.Background(), proto.MachineRequest{MachineID: "vps", MachineName: "vps", Action: "send", Access: "full", Bytes: 60 * 1024 * 1024}, "a")
		done <- err
	}()
	for len(s.broker.Open()) == 0 {
		runtime.Gosched()
	}
	r := s.broker.Open()[0]
	if r.Machine.Bytes != 60*1024*1024 || len(r.Options) != 0 {
		t.Fatal(r)
	}
	s.broker.Resolve(r.RequestID, broker.Answer{Decision: "deny", Who: "owner"})
	if err := <-done; err == nil {
		t.Fatal("sent without approval")
	}
}
