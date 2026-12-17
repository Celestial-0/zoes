package botstore

import (
	"errors"
	"reflect"
	"strings"
	"testing"
)

// house is an ask-mode PM leading a full-access Tech Lead that may use Read, Grep and Bash, in project p1.
func house(t *testing.T, f *fixture) (Group, Bot, Bot) {
	t.Helper()
	pm := f.bot(t, Bot{Name: "PM", TemplateKey: "pm", Access: "ask", Project: "p1"})
	tl := f.bot(t, Bot{Name: "Tech Lead", TemplateKey: "tech-lead", Access: "full", Tools: []string{"Read", "Grep", "Bash"}, Project: "p1"})
	return f.group(t, Group{ID: "team-a", Name: "House", Project: "p1", Folder: "teams/team-a"}, pm, tl), pm, tl
}

func (f *fixture) run(t *testing.T, spec RunSpec, sid string) Run {
	t.Helper()
	r, err := f.s.NewRun(spec, sid, 5)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

// A root run starts its chain: itself at depth 0, the bot's mode, the person who started it as approver.
func TestARootRunStartsItsChainWithItsApproverAndTheBotsMode(t *testing.T) {
	f := newStore(t)
	g, pm, _ := house(t, f)
	r := f.run(t, RunSpec{BotID: pm.ID, Kind: KindChat, Approver: Owner}, "sid-1")
	want := Run{ID: r.ID, BotID: pm.ID, Kind: KindChat, Root: r.ID, Chain: []string{pm.ID}, Group: g.ID, Identity: "app",
		EffectiveMode: "ask", Approver: Owner, Project: "p1", SessionID: "sid-1", CreatedAt: 5}
	if !reflect.DeepEqual(r, want) {
		t.Fatalf("%+v\nwant %+v", r, want)
	}
	if got, err := f.s.Run(r.ID); err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("%+v %v", got, err)
	}
	if rest, _ := strings.CutPrefix(r.ID, "run_"); len(rest) != 26 {
		t.Fatal(r.ID)
	}
	if _, err := f.s.NewRun(RunSpec{BotID: pm.ID, Kind: KindChat}, "sid-2", 5); err == nil {
		t.Fatal("a root run with nobody to approve its requests")
	}
	if _, err := f.s.NewRun(RunSpec{BotID: pm.ID, Kind: KindChat, Approver: Owner}, "", 5); err == nil {
		t.Fatal("a run bound to no session")
	}
}

// A full-access bot's own root run keeps full access; handed work by an ask-mode bot, it runs in ask.
func TestADelegatedRunTakesTheStrictestModeAndTheChainsApprover(t *testing.T) {
	f := newStore(t)
	_, pm, tl := house(t, f)
	home := f.run(t, RunSpec{BotID: tl.ID, Kind: KindChat, Approver: Owner}, "sid-tl")
	if home.EffectiveMode != "full" {
		t.Fatalf("the Tech Lead's home chat: %q", home.EffectiveMode)
	}
	root := f.run(t, RunSpec{BotID: pm.ID, Kind: KindChat, Approver: "someone"}, "sid-pm")
	child := f.run(t, RunSpec{BotID: tl.ID, Kind: KindDelegated, Parent: root.ID, Approver: "ignored"}, "sid-child")
	if child.EffectiveMode != "ask" || child.Approver != "someone" || child.Depth != 1 || child.Root != root.ID ||
		child.ParentRun != root.ID || !reflect.DeepEqual(child.Chain, []string{pm.ID, tl.ID}) || child.Group != root.Group {
		t.Fatalf("%+v", child)
	}
	if got, err := f.s.Delegator(child); err != nil || got.ID != root.ID {
		t.Fatalf("%+v %v", got, err)
	}
	if got, err := f.s.Root(child); err != nil || got.ID != root.ID {
		t.Fatalf("%+v %v", got, err)
	}
	if _, err := f.s.Delegator(root); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
	auto := f.run(t, RunSpec{BotID: tl.ID, Kind: KindAutomation, Automation: "auto-1", Access: "edits", Approver: Owner}, "sid-auto")
	if auto.EffectiveMode != "edits" || auto.Automation != "auto-1" {
		t.Fatalf("%+v", auto)
	}
}

// A worker is its parent's bot, on its chain at its depth with its identity and approver, tools narrowed.
func TestAWorkerKeepsItsBotRunsChainDepthIdentityAndApprover(t *testing.T) {
	f := newStore(t)
	_, pm, tl := house(t, f)
	root := f.run(t, RunSpec{BotID: pm.ID, Kind: KindChat, Approver: Owner}, "sid-pm")
	child := f.run(t, RunSpec{BotID: tl.ID, Kind: KindDelegated, Parent: root.ID, Tools: []string{"Bash", "Write", "Read"}}, "sid-child")
	if !reflect.DeepEqual(child.Tools, []string{"Read", "Bash"}) {
		t.Fatalf("a delegation widened the tools: %q", child.Tools)
	}
	w := f.run(t, RunSpec{Kind: KindWorker, Parent: child.ID, Tools: []string{"Read", "Edit"}}, "sid-w")
	if w.BotID != tl.ID || w.Depth != 1 || !reflect.DeepEqual(w.Chain, child.Chain) || w.EffectiveMode != "ask" ||
		w.Identity != child.Identity || w.Approver != Owner || w.Root != root.ID || !reflect.DeepEqual(w.Tools, []string{"Read"}) {
		t.Fatalf("%+v", w)
	}
	if _, err := f.s.NewRun(RunSpec{Kind: KindWorker}, "sid-x", 5); err == nil {
		t.Fatal("a worker with no bot run above it")
	}
}

// The run's identity is the bot's override, else the group's choice.
func TestARunsIdentityIsTheBotsOverrideElseItsGroups(t *testing.T) {
	f := newStore(t)
	a, b := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B", GitHubIdentity: "app"})
	f.group(t, Group{Name: "Mine", GitHubIdentity: "owner"}, a, b)
	if r := f.run(t, RunSpec{BotID: a.ID, Kind: KindChat, Approver: Owner}, "s1"); r.Identity != "owner" {
		t.Fatal(r.Identity)
	}
	if r := f.run(t, RunSpec{BotID: b.ID, Kind: KindChat, Approver: Owner}, "s2"); r.Identity != "app" {
		t.Fatal(r.Identity)
	}
}

// A run is found by its agent and terminal once bound, with the claude process it was bound to.
func TestARunIsFoundByItsAgentAndTerminalOnceBound(t *testing.T) {
	f := newStore(t)
	_, pm, _ := house(t, f)
	r := f.run(t, RunSpec{BotID: pm.ID, Kind: KindChat, Approver: Owner}, "sid-1")
	if _, err := f.s.RunOfAgent("a1"); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
	if err := f.s.BindProcess(r.ID, 4242, 99); err != nil {
		t.Fatal(err)
	}
	if err := f.s.Bind(r.ID, "t1", "a1"); err != nil {
		t.Fatal(err)
	}
	for _, find := range []func() (Run, error){func() (Run, error) { return f.s.RunOfAgent("a1") }, func() (Run, error) { return f.s.RunOfTerminal("t1") }} {
		if got, err := find(); err != nil || got.ID != r.ID || got.ClaudePID != 4242 || got.ClaudeStarted != 99 || got.Agent != "a1" {
			t.Fatalf("%+v %v", got, err)
		}
	}
	if err := f.s.Bind("run_nope", "t", "a"); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
	if err := f.s.BindProcess(r.ID, 0, 1); err == nil {
		t.Fatal("bound pid 0")
	}
	if _, err := f.s.RunOfAgent(""); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
}
