package orch

import (
	"context"
	"testing"
)

func TestAgentCommandsAreRefusedBeforeTheyEnterTheEngine(t *testing.T) {
	e := NewEngine(openTest(t), &fakeEffector{})
	defer e.Close()
	asked := false
	e.AuthorizeAgent = func(_ context.Context, caller string, cmd Command) (string, error) {
		asked = caller == "caller" && cmd.Kind == CmdMessageSend
		return "", refuse(CodeForbidden, "denied")
	}
	_, err := e.DispatchAgent(context.Background(), "caller", NewCommand("", CmdMessageSend, "remote/child", SendPayload{Text: "go"}))
	if !asked || err == nil {
		t.Fatalf("asked %v error %v", asked, err)
	}
}

func TestUserCommandsByHandDoNotAskTheAgentPolicy(t *testing.T) {
	e := NewEngine(openTest(t), &fakeEffector{})
	defer e.Close()
	asked := false
	e.AuthorizeAgent = func(context.Context, string, Command) (string, error) {
		asked = true
		return "", refuse(CodeForbidden, "denied")
	}
	_, _ = e.Dispatch(NewCommand("", CmdMessageSend, "session", SendPayload{Text: "go"}))
	if asked {
		t.Fatal("user action entered agent policy")
	}
}

func TestAnAccessCeilingNarrowsTheTaskBeforeTheLaunchIsSaved(t *testing.T) {
	st := parentState("working", 0)
	st.Session.Access = "full"
	cmd := NewCommand("c", CmdDelegate, "p", DelegatePayload{Agent: "codex", Brief: "fix", Environment: "vps"})
	cmd.AccessCeiling = "edits"
	d, err := decide(st, cmd)
	if err != nil {
		t.Fatal(err)
	}
	if d.Delegations[0].Access != "edits" || launchPayload(t, d.Effects[0]).Access != "edits" {
		t.Fatalf("%+v", d)
	}
	if st.Session.Access != "full" {
		t.Fatal("caller's access changed")
	}
}
