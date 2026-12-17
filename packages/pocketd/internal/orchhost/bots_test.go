package orchhost

import (
	"context"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/hub"
	"pocketd/internal/launch"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb"
	"pocketd/internal/timeline"
)

type botsFixture struct {
	h                *Host
	pm, qa, seo      botstore.Bot
	group            botstore.Group
	pmRun, qaRun, wk botstore.Run
	raised           [][2]string
}

// A PM and a QA share a group; SEO is in none. The PM's chat (agent-pm) is the root, QA runs a job the PM handed it
// (agent-qa), and the PM has a worker (agent-w). A session "ghost" is a bot with no run, "solo" is no bot.
func newBotsFixture(t *testing.T) *botsFixture {
	t.Helper()
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	s := botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil })
	f := &botsFixture{}
	mk := func(name, key string) botstore.Bot {
		b, err := s.CreateBot(botstore.Bot{Name: name, TemplateKey: key, Access: "full"}, []byte("soul"), nil, 1)
		if err != nil {
			t.Fatal(err)
		}
		return b
	}
	f.pm, f.qa, f.seo = mk("PM", "pm"), mk("QA", "qa"), mk("SEO", "")
	if f.group, err = s.CreateGroup(botstore.Group{Name: "Crew", Folder: "groups/grp-test", GitHubIdentity: botstore.IdentityApp}, []string{f.pm.ID, f.qa.ID}, 1); err != nil {
		t.Fatal(err)
	}
	run := func(spec botstore.RunSpec, agentID string) botstore.Run {
		r, err := s.NewRun(spec, "sid-"+agentID, 1)
		if err != nil {
			t.Fatal(err)
		}
		if err := s.Bind(r.ID, "t-"+agentID, agentID); err != nil {
			t.Fatal(err)
		}
		r.Agent = agentID
		return r
	}
	f.pmRun = run(botstore.RunSpec{BotID: f.pm.ID, Kind: botstore.KindChat, Access: "full", Approver: botstore.Owner}, "agent-pm")
	f.qaRun = run(botstore.RunSpec{BotID: f.qa.ID, Kind: botstore.KindDelegated, Parent: f.pmRun.ID, Group: f.group.ID}, "agent-qa")
	f.wk = run(botstore.RunSpec{BotID: f.pm.ID, Kind: botstore.KindWorker, Parent: f.pmRun.ID}, "agent-w")
	reg := agent.NewRegistry(hub.New())
	reg.Add("ghost", "/r", "claude", nil).SetBot(&proto.Bot{Role: "pm", Name: "PM"})
	reg.Add("solo", "/r", "claude", nil)
	f.h = &Host{Registry: reg, Bots: s, NeedsYou: func(agentID, text string) { f.raised = append(f.raised, [2]string{agentID, text}) }}
	return f
}

// Any bot's name, in any case, resolves to its bot on the host, through the group the two share if they share one;
// the root is the PM's chat, and the hop names the caller for the turn's text.
func TestABotNameResolvesToAnyBotOnTheHost(t *testing.T) {
	f := newBotsFixture(t)
	hop := f.h.Hop("agent-pm", "qa")
	if hop.Err != nil || hop.Caller == nil || hop.Caller.ID != f.pmRun.ID || hop.Target != f.qa.ID || hop.Group != f.group.ID || hop.Root != "agent-pm" || hop.From != "PM" {
		t.Fatalf("hop = %+v, err %v", hop, hop.Err)
	}
	if out := f.h.Hop("agent-pm", "SEO"); out.Err != nil || out.Target != f.seo.ID || out.Group != "" {
		t.Fatalf("a bot in no shared group: %+v, err %v", out, out.Err)
	}
	if back := f.h.Hop("agent-qa", "PM"); back.Err != nil || back.Target != f.pm.ID {
		t.Fatalf("a hand-off back up the chain: %+v, err %v", back, back.Err)
	}
	for _, name := range []string{"", "dev"} {
		if w := f.h.Hop("agent-pm", name); w.Err != nil || w.Target != "" || w.Caller == nil {
			t.Errorf("worker start %q: %+v", name, w)
		}
	}
}

// "dev", the old worker role, still names a bot that has that name.
func TestABotNamedDevIsFoundBeforeTheOldWorkerRole(t *testing.T) {
	f := newBotsFixture(t)
	dev, err := f.h.Bots.CreateBot(botstore.Bot{Name: "Dev"}, nil, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	for _, from := range []string{"agent-pm", "solo"} {
		if hop := f.h.Hop(from, "dev"); hop.Err != nil || hop.Target != dev.ID {
			t.Errorf("%s naming dev: %+v", from, hop)
		}
	}
}

// Each refusal carries bot names and the chain root, and HopRefused raises it there for the owner.
func TestARefusedHopNamesTheBotsAndIsRaisedOnTheRoot(t *testing.T) {
	f := newBotsFixture(t)
	for _, c := range []struct {
		session, name, code, from, to string
	}{
		{"agent-pm", "PM", botstore.CodeSelfHandoff, "PM", "PM"},
		{"agent-qa", "Nobody", botstore.CodeUnknownBot, "QA", "Nobody"},
		{"agent-w", "QA", botstore.CodeChainTooDeep, "PM", "QA"},
		{"agent-w", "", botstore.CodeChainTooDeep, "PM", ""},
	} {
		hop := f.h.Hop(c.session, c.name)
		if hop.Err == nil || hop.Err.Code != c.code || hop.Err.From != c.from || hop.Err.To != c.to || hop.Root != "agent-pm" {
			t.Errorf("%s -> %q: %+v, err %+v", c.session, c.name, hop, hop.Err)
			continue
		}
		f.h.HopRefused(hop)
	}
	if len(f.raised) != 4 || f.raised[1][0] != "agent-pm" || !strings.Contains(f.raised[1][1], "QA could not hand work to Nobody") {
		t.Fatalf("raised %v", f.raised)
	}
}

// A session that is no bot may hand work to a bot, by a name the host has; with no name it gets no hop at all.
func TestASessionThatIsNoBotHandsWorkToABot(t *testing.T) {
	f := newBotsFixture(t)
	if hop := f.h.Hop("solo", "QA"); hop.Caller != nil || hop.Err != nil || hop.Target != f.qa.ID {
		t.Fatalf("solo naming QA: %+v", hop)
	}
	if hop := f.h.Hop("solo", "Nobody"); hop.Err == nil || hop.Err.Code != botstore.CodeUnknownBot {
		t.Fatalf("solo naming no bot: %+v", hop)
	}
	if hop := f.h.Hop("solo", ""); !reflect.DeepEqual(hop, orch.Hop{}) {
		t.Fatalf("solo starting a child: %+v", hop)
	}
	f.h.HopRefused(f.h.Hop("solo", "Nobody"))
	if len(f.raised) != 0 {
		t.Fatalf("a refusal with no chain raised %v", f.raised)
	}
}

// A launch naming a bot starts a new delegated run of it under the caller's run; no bot launches a worker of it.
func TestAHandOffLaunchesANewRunOfTheMemberOrAWorker(t *testing.T) {
	f := newBotsFixture(t)
	b, err := f.h.bot(orch.LaunchPayload{Agent: "claude", Parent: "agent-pm", Bot: "QA", BotID: f.qa.ID})
	if want := (&bots.Bot{ID: f.qa.ID, Kind: botstore.KindDelegated, Parent: f.pmRun.ID, Group: f.pmRun.Group}); err != nil || !reflect.DeepEqual(b, want) {
		t.Fatalf("member: %+v, %v; want %+v", b, err, want)
	}
	b, err = f.h.bot(orch.LaunchPayload{Agent: "claude", Parent: "agent-pm"})
	if want := (&bots.Bot{ID: f.pm.ID, Kind: botstore.KindWorker, Parent: f.pmRun.ID, Group: f.pmRun.Group}); err != nil || !reflect.DeepEqual(b, want) {
		t.Fatalf("worker: %+v, %v; want %+v", b, err, want)
	}
}

// A launch under a bot always runs as one: a bot with no run and a 0.1.81 role launch launch nothing; a session that is no bot still starts a plain child.
func TestALaunchUnderABotNeverRunsAsNoBot(t *testing.T) {
	f := newBotsFixture(t)
	for _, c := range []struct {
		name string
		p    orch.LaunchPayload
		code string
	}{
		{"a bot with no run", orch.LaunchPayload{Agent: "claude", Parent: "ghost"}, orch.CodeForbidden},
		{"a queued 0.1.81 role", orch.LaunchPayload{Agent: "claude", Parent: "solo", Bot: "qa"}, orch.CodeInvalid},
	} {
		if b, err := f.h.bot(c.p); b != nil || orch.AsFailure(err) == nil || orch.AsFailure(err).Code != c.code {
			t.Errorf("%s: %+v, %v, want %s", c.name, b, err, c.code)
		}
	}
	if b, err := f.h.bot(orch.LaunchPayload{Agent: "claude", Parent: "solo"}); b != nil || err != nil {
		t.Errorf("a plain child: %+v, %v", b, err)
	}
}

// EndHome leaves the Home chat's turn be, then opens the bot's next Home chat at once and closes the old one.
func TestEndingAHomeChatWaitsForItsTurnThenOpensTheNext(t *testing.T) {
	f := newBotsFixture(t)
	l := launch.New(nil, nil, nil, nil)
	l.Bots = launch.Bots{Store: f.h.Bots}
	f.h.Launcher = l
	if err := f.h.Bots.SetBotTerminal(f.qa.ID, "t-home1"); err != nil {
		t.Fatal(err)
	}
	f.h.Registry.Add("home-1", "/r", "claude", nil).SetTerminal("t-home1")
	var busy atomic.Bool
	busy.Store(true)
	f.h.homeBusy = func(id string) bool { return id == "home-1" && busy.Load() }
	started, closed := make(chan proto.LaunchSpec, 1), make(chan string, 1)
	f.h.startHome = func(spec proto.LaunchSpec) launch.Result {
		started <- spec
		return launch.Result{AgentID: "home-2", TerminalID: "t-home2"}
	}
	f.h.CloseTerminal = func(id string) { closed <- id }
	if err := f.h.EndHome(context.Background(), f.qa.ID); err != nil {
		t.Fatal(err)
	}
	select {
	case spec := <-started:
		t.Fatalf("a new Home chat started mid-turn: %+v", spec)
	case id := <-closed:
		t.Fatalf("the Home chat closed mid-turn: %s", id)
	case <-time.After(300 * time.Millisecond):
	}
	busy.Store(false)
	select {
	case spec := <-started:
		if spec.Bot == nil || spec.Bot.ID != f.qa.ID || spec.Bot.Kind != botstore.KindChat || !spec.Chat {
			t.Fatalf("next Home chat = %+v", spec)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("no new Home chat opened")
	}
	select {
	case id := <-closed:
		if id != "t-home1" {
			t.Fatalf("closed terminal %q", id)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("the old Home chat stayed open")
	}
	if b, _ := f.h.Bots.Bot(f.qa.ID); b.Terminal != "t-home2" {
		t.Fatalf("the bot's Home chat is %q", b.Terminal)
	}
}

// An ending Home chat whose queue the next one can't take, having closed at once, stays open to answer it.
func TestAnEndedHomeChatStaysOpenWhileItsQueueHasNowhereToGo(t *testing.T) {
	f := newBotsFixture(t)
	l := launch.New(nil, nil, nil, nil)
	l.Bots = launch.Bots{Store: f.h.Bots}
	f.h.Launcher = l
	if err := f.h.Bots.SetBotTerminal(f.qa.ID, "t-home1"); err != nil {
		t.Fatal(err)
	}
	f.h.Registry.Add("home-1", "/r", "claude", nil).SetTerminal("t-home1")
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	e := orch.NewEngine(store, f.h)
	t.Cleanup(e.Close)
	f.h.SetEngine(e)
	e.Live = func(id string) (orch.Session, bool) {
		status := "working"
		if id == "home-2" {
			status = "closed"
		}
		return orch.Session{ID: id, Agent: "claude", Access: "full", Status: status, Project: "/r", Cwd: "/r"}, true
	}
	if _, err := e.Dispatch(orch.NewCommand("", orch.CmdMessageSend, "home-1", orch.SendPayload{Text: "Test the login", Mode: "queue"})); err != nil {
		t.Fatal(err)
	}
	opened, closed := make(chan bool, 1), make(chan string, 1)
	f.h.homeBusy = func(string) bool { return false }
	f.h.startHome = func(proto.LaunchSpec) launch.Result {
		opened <- true
		return launch.Result{AgentID: "home-2", TerminalID: "t-home2"}
	}
	f.h.CloseTerminal = func(id string) { closed <- id }
	if err := f.h.EndHome(context.Background(), f.qa.ID); err != nil {
		t.Fatal(err)
	}
	<-opened
	select {
	case id := <-closed:
		t.Fatalf("closed %q with a message still queued", id)
	case <-time.After(500 * time.Millisecond):
	}
	if q, _ := store.Queue("home-1", true); len(q) != 1 || q[0].State != orch.EntryPending {
		t.Fatalf("queue = %+v, want the message still pending", q)
	}
}

// hostHome is a linked host on which each bot's Home chat is the one named.
type hostHome string

func (h hostHome) Open(botstore.Bot, string) (string, error) { return string(h), nil }
func (hostHome) Live(string) bool                            { return true }
func (hostHome) Close(string)                                {}

// movedBot is QA, moved to linked host box-a while its Home chat home-1 runs here, with what closes a chat here.
func movedBot(t *testing.T, next hostHome) (*botsFixture, <-chan string) {
	t.Helper()
	f := newBotsFixture(t)
	l := launch.New(nil, nil, nil, nil)
	l.Bots, l.Remote = launch.Bots{Store: f.h.Bots}, next
	f.h.Launcher = l
	f.h.Registry.Add("home-1", "/r", "claude", nil).SetTerminal("t-home1")
	if err := f.h.Bots.SetBotTerminal(f.qa.ID, "t-home1"); err != nil {
		t.Fatal(err)
	}
	host := "box-a"
	if _, err := f.h.Bots.UpdateBot(f.qa.ID, botstore.BotPatch{RunsOn: &host}); err != nil {
		t.Fatal(err)
	}
	closed := make(chan string, 1)
	f.h.CloseTerminal = func(id string) { closed <- id }
	return f, closed
}

// A bot opened on its new computer before its old chat ended keeps that Home chat: moving starts no other.
func TestAMovedBotKeepsTheHomeChatItAlreadyOpenedThere(t *testing.T) {
	f, closed := movedBot(t, "box-a/third")
	if err := f.h.Bots.SetHome(f.qa.ID, "box-a", "", "box-a/new"); err != nil {
		t.Fatal(err)
	}
	f.h.MoveHome(f.qa.ID, "home-1")
	select {
	case id := <-closed:
		if id != "t-home1" {
			t.Fatalf("closed %q", id)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("the chat on the old computer stayed open")
	}
	if b, _ := f.h.Bots.Bot(f.qa.ID); b.RemoteHome != "box-a/new" {
		t.Fatalf("the bot's Home chat is %q, want the one already open there", b.RemoteHome)
	}
}

// A bot moved back before its old chat ended has that chat as its Home again, so it isn't closed.
func TestABotMovedBackKeepsItsOldHomeChatOpen(t *testing.T) {
	f, closed := movedBot(t, "home-1")
	f.h.MoveHome(f.qa.ID, "home-1")
	select {
	case id := <-closed:
		t.Fatalf("closed %q, the bot's Home", id)
	case <-time.After(500 * time.Millisecond):
	}
	if b, _ := f.h.Bots.Bot(f.qa.ID); b.RemoteHome != "home-1" {
		t.Fatalf("the bot's Home chat is %q", b.RemoteHome)
	}
}

// A hand-off through the engine opens the target bot's Home chat and sends it the turn, whose timeline item names
// the bot that handed it over.
func TestAHandOffOpensTheTargetsHomeAndItsItemNamesTheSender(t *testing.T) {
	f := newBotsFixture(t)
	l := launch.New(nil, nil, nil, nil)
	l.Bots = launch.Bots{Store: f.h.Bots}
	f.h.Launcher = l
	f.h.Registry.Add("agent-pm", "/r", "claude", &promptRecorder{}).Working()
	home := &promptRecorder{}
	var opened atomic.Int32
	f.h.startHome = func(spec proto.LaunchSpec) launch.Result {
		if spec.Bot == nil || spec.Bot.ID != f.qa.ID || spec.Bot.Kind != botstore.KindChat {
			t.Errorf("Home spec = %+v", spec)
		}
		opened.Add(1)
		f.h.Registry.Add("home-qa", "/r", "claude", home).SetTerminal("t-home-qa")
		return launch.Result{AgentID: "home-qa", TerminalID: "t-home-qa"}
	}
	store, err := orch.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	e := orch.NewEngine(store, f.h)
	t.Cleanup(e.Close)
	f.h.SetEngine(e)
	e.Bots, e.Refused = f.h.Hop, f.h.HopRefused
	e.Agent = func(string) orch.AgentInfo {
		return orch.AgentInfo{Known: true, Access: []string{"settings", "ask", "edits", "auto", "full"}, CanSteer: true}
	}
	e.Live = func(id string) (orch.Session, bool) {
		a, err := f.h.Registry.Get(id)
		if err != nil {
			return orch.Session{}, false
		}
		s := a.Summary()
		return orch.Session{ID: s.ID, Agent: s.Provider, Access: "full", Status: s.Status, Project: "/r", Cwd: s.Cwd}, true
	}
	if _, err := e.DispatchWait(orch.NewCommand("", orch.CmdDelegate, "agent-pm", orch.DelegatePayload{
		Agent: "claude", Title: "Test the login form", Brief: "Test the login form on feature/login.", Bot: "QA"}), 3*time.Second); err != nil {
		t.Fatal(err)
	}
	for deadline := time.Now().Add(3 * time.Second); len(home.prompts()) == 0 && time.Now().Before(deadline); {
		time.Sleep(5 * time.Millisecond)
	}
	sent := home.prompts()
	if opened.Load() != 1 || len(sent) != 1 {
		t.Fatalf("Home opened %d times, got %q", opened.Load(), sent)
	}
	if b, _ := f.h.Bots.Bot(f.qa.ID); b.Terminal != "t-home-qa" {
		t.Fatalf("QA's Home chat is %q", b.Terminal)
	}
	a, _ := f.h.Registry.Get("home-qa")
	it, _ := a.Timeline.Apply(timeline.Event{Kind: "user", Text: sent[0]}, 1)
	if it.Origin != orch.OriginHandoff || it.From != "PM" {
		t.Fatalf("the hand-off's item: origin %q, from %q", it.Origin, it.From)
	}
	if it.Via == nil || it.Via.Kind != proto.ViaHandoff || it.Via.From != f.pm.ID || it.Via.Brief != "Test the login form on feature/login." {
		t.Fatalf("the hand-off's item: via %+v", it.Via)
	}
}

func TestABotsTicketGoesToTheProjectItsRunIsInElseItsOwn(t *testing.T) {
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	own, other := t.TempDir(), t.TempDir()
	for _, p := range []string{own, other} {
		if err := reg.AddProject(p, nil); err != nil {
			t.Fatal(err)
		}
	}
	s := botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil })
	b, err := s.CreateBot(botstore.Bot{Name: "CI", Access: "full", Project: reg.Load().Repos[own].ID}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	h := &Host{Projects: reg, Bots: s}
	if got := h.BotProject(botstore.Run{BotID: b.ID, Project: other}); got != other {
		t.Errorf("a run in another project files into %q, want %q", got, other)
	}
	if got := h.BotProject(botstore.Run{BotID: b.ID, Project: filepath.Join(home, "state/bots", b.ID)}); got != own {
		t.Errorf("a Home run files into %q, want the bot's project %q", got, own)
	}
}

// A Home run's Project is the bot's folder, which no project lists: its workers go to the bot's project.
func TestAHomeChatsWorkerGoesToTheBotsProject(t *testing.T) {
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	own := t.TempDir()
	if err := reg.AddProject(own, nil); err != nil {
		t.Fatal(err)
	}
	s := botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil })
	b, err := s.CreateBot(botstore.Bot{Name: "CI", Access: "full", Project: reg.Load().Repos[own].ID}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	run, err := s.NewRun(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Access: "full", Approver: botstore.Owner, Project: s.Dir(b.ID)}, "sid", 1)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.Bind(run.ID, "t-ci", "agent-ci"); err != nil {
		t.Fatal(err)
	}
	h := &Host{Projects: reg, Bots: s}
	if got := h.Hop("agent-ci", "").Project; got != own {
		t.Errorf("a worker goes to %q, want the bot's project %q", got, own)
	}
	if got := h.Hop("agent-ci", "").Projects; !slices.Equal(got, []string{own}) {
		t.Errorf("its workers may go to %q, want only %q", got, own)
	}
}
