package orchhost

import (
	"context"
	"testing"

	"pocketd/internal/agent"
	"pocketd/internal/broker"
	"pocketd/internal/hosts"
	"pocketd/internal/hub"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb"
)

func TestTheCardNamesTheRecordedMachineAndTheCallersProject(t *testing.T) {
	home, project := t.TempDir(), t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	projects, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	if err := projects.AddProject(project, nil); err != nil {
		t.Fatal(err)
	}
	manager, err := hosts.Open(db, hosts.Paths{Home: home}, func() []string { return nil }, "test", "This Mac")
	if err != nil {
		t.Fatal(err)
	}
	host, err := manager.Add(hosts.Target{Kind: "alias", Name: "vps"}, "Recorded VPS")
	if err != nil {
		t.Fatal(err)
	}
	hub := hub.New()
	agents := agent.NewRegistry(hub)
	a := agents.Add("caller", project, "claude", nil)
	a.SetAccess("full")
	b := broker.New(hub)
	policy := machinepolicy.New(db, b)
	stop := policy.Client()
	defer stop()
	asked := 0
	b.OnAsk = func(r proto.PermissionRequest) {
		asked++
		if r.Machine.MachineName != "Recorded VPS" || r.Machine.Title != "Agent text is only the title" && r.Machine.Title != "" || r.Machine.ProjectID != projects.Load().Repos[project].ID {
			t.Errorf("%+v", r.Machine)
		}
		b.Resolve(r.RequestID, broker.Answer{Decision: "allow", Who: "user-1"})
	}
	h := &Host{Registry: agents, Projects: projects, Hosts: manager, Policy: policy}
	cmd := orch.NewCommand("", orch.CmdDelegate, a.ID(), orch.DelegatePayload{Environment: host.ID, Title: "Agent text is only the title"})
	if _, err := h.AuthorizeAgent(orch.AgentContext(context.Background()), a.ID(), cmd); err != nil {
		t.Fatal(err)
	}
	if asked != 1 {
		t.Fatal("no launch card")
	}
	for _, kind := range []string{orch.CmdMessageSend, orch.CmdSessionClose} {
		cmd = orch.NewCommand("", kind, host.ID+"/child", nil)
		if _, err := h.AuthorizeAgent(orch.AgentContext(t.Context()), a.ID(), cmd); err != nil {
			t.Fatal(err)
		}
	}
	cmd = orch.NewCommand("", orch.CmdTransferMerge, a.ID(), orch.TransferPayload{TargetID: host.ID + "/child"})
	if _, err := h.AuthorizeAgent(orch.AgentContext(t.Context()), a.ID(), cmd); err != nil {
		t.Fatal(err)
	}
	if asked != 4 {
		t.Fatal("a remote message or removal skipped the card")
	}

	if _, err := h.AuthorizeMachine(orch.AgentContext(t.Context()), a.ID(), host.Name, "link", "", false); err != nil {
		t.Fatal(err)
	}
	if asked != 5 {
		t.Fatal("a machine named by its record skipped the link card")
	}
	if err := policy.Set(proto.MachinePolicy{MachineID: host.ID, AgentsFromOthers: "nothing", HighestAccess: "full"}, "user-1"); err != nil {
		t.Fatal(err)
	}
	if h.VisibleSession(host.ID + "/child") {
		t.Fatal("nothing revealed a remote session")
	}
	if !h.VisibleSession(a.ID()) {
		t.Fatal("local session hidden")
	}
}
