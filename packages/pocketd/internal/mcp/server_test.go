package mcp

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
	"pocketd/internal/timeline"
)

type launcher struct {
	mu  sync.Mutex
	ran []orch.Effect
}

func (l *launcher) Run(ctx context.Context, e orch.Effect) (map[string]any, error) {
	l.mu.Lock()
	l.ran = append(l.ran, e)
	l.mu.Unlock()
	switch e.Kind {
	case orch.EffLaunch:
		return map[string]any{"childId": "child", "targetId": "t-child"}, nil
	case orch.EffForkLaunch:
		return map[string]any{"childId": "fork", "targetId": "t-fork"}, nil
	case orch.EffHandoff:
		return map[string]any{"childId": "home"}, nil
	}
	return nil, nil
}

func (l *launcher) effects(kind string) []orch.Effect {
	l.mu.Lock()
	defer l.mu.Unlock()
	var out []orch.Effect
	for _, e := range l.ran {
		if e.Kind == kind {
			out = append(out, e)
		}
	}
	return out
}

func (l *launcher) launches() []orch.Effect {
	l.mu.Lock()
	defer l.mu.Unlock()
	var out []orch.Effect
	for _, e := range l.ran {
		if e.Kind == orch.EffLaunch {
			out = append(out, e)
		}
	}
	return out
}

type host struct {
	engine  *orch.Engine
	parent  proto.AgentSummary
	sched   Schedules
	envs    Environments
	prs     map[string]*proto.PR // by tree
	bots    *botstore.Store
	board   *board.Store
	project string
	// outsideGit is the parent's Project not being a git repository.
	outsideGit bool

	mu         sync.Mutex
	others     map[string]proto.AgentSummary
	items      map[string][]proto.Item
	tasks      map[string]string // "session/toolUseId" to task id
	background map[string]bool
	endedHomes []string // bot ids whose Home chat EndHome ended
}

func (h *host) Engine() *orch.Engine { return h.engine }
func (h *host) SessionIn(terminal string) (proto.AgentSummary, bool) {
	return h.parent, terminal == h.parent.TerminalID
}
func (h *host) Summary(id string) (proto.AgentSummary, bool) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if id == h.parent.ID {
		return h.parent, true
	}
	s, ok := h.others[id]
	return s, ok
}
func (h *host) Items(id string) []proto.Item {
	h.mu.Lock()
	defer h.mu.Unlock()
	return h.items[id]
}
func (h *host) Agents() []AgentKind {
	return []AgentKind{{ID: "claude", Installed: true, Parent: true, Access: proto.Accesses}, {ID: "codex", Installed: true, Parent: true, Access: []string{"ask", "edits", "full"}},
		{ID: "pi", Installed: true, Access: []string{"full"}, NeverAsks: true}}
}
func (h *host) Models(string) []string                      { return nil }
func (h *host) Efforts(string) []string                     { return nil }
func (h *host) InBackground(_, id string) bool              { return h.background[id] }
func (h *host) TaskOf(session, toolUseID string) string     { return h.tasks[session+"/"+toolUseID] }
func (h *host) Dirty(string) bool                           { return false }
func (h *host) OutsideGit(string) bool                      { return h.outsideGit }
func (h *host) Schedules() Schedules                        { return h.sched }
func (h *host) Environments() Environments                  { return h.envs }
func (h *host) PR(_ context.Context, tree string) *proto.PR { return h.prs[tree] }
func (h *host) BotStore() *botstore.Store                   { return h.bots }
func (h *host) Board() Board {
	if h.board == nil {
		return nil
	}
	return h.board
}
func (h *host) BotProject(botstore.Run) string      { return h.project }
func (h *host) Record(string, timeline.Event) error { return nil }

func (h *host) KickoffBot(string) error { return nil }

func (h *host) EndHome(_ context.Context, botID string) error {
	h.mu.Lock()
	defer h.mu.Unlock()
	h.endedHomes = append(h.endedHomes, botID)
	return nil
}

type fixture struct {
	srv    *httptest.Server
	tokens *Tokens
	store  *orch.Store
	eff    *launcher
	token  string
	engine *orch.Engine
	host   *host
	tools  *Toolkit
}

func newFixture(t *testing.T) *fixture { return newFixtureAs(t, "working", "full") }

// newFixtureAs is a fixture whose calling session is in status with access.
func newFixtureAs(t *testing.T, status, access string) *fixture {
	t.Helper()
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { store.Close() })
	eff := &launcher{}
	e := orch.NewEngine(store, eff)
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t-parent", Provider: "claude", Access: access, Status: status, Project: "/repo", Cwd: "/repo"}
	h := &host{engine: e, parent: parent, others: map[string]proto.AgentSummary{}, items: map[string][]proto.Item{}, tasks: map[string]string{}, background: map[string]bool{}}
	e.Agent = func(string) orch.AgentInfo {
		return orch.AgentInfo{Known: true, Access: []string{"ask", "edits", "auto", "full"}}
	}
	e.Live = func(id string) (orch.Session, bool) {
		s, ok := h.Summary(id)
		if !ok {
			return orch.Session{}, false
		}
		return orch.Session{ID: id, Agent: s.Provider, Access: s.Access, Status: s.Status, Project: s.Project, Cwd: s.Cwd}, true
	}
	t.Cleanup(e.Close)
	tokens := NewTokens(store)
	token, err := tokens.Issue(parent.TerminalID, "claude")
	if err != nil {
		t.Fatal(err)
	}
	tools := NewToolkit(h)
	s := &Server{Tokens: tokens, Tools: tools, Version: "test"}
	srv := httptest.NewServer(s.Handler())
	t.Cleanup(srv.Close)
	return &fixture{srv: srv, tokens: tokens, store: store, eff: eff, token: token, engine: e, host: h, tools: tools}
}

func (f *fixture) rpc(t *testing.T, path, token, body string) (*http.Response, map[string]any) {
	t.Helper()
	req, _ := http.NewRequest(http.MethodPost, f.srv.URL+path, strings.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var out map[string]any
	json.NewDecoder(resp.Body).Decode(&out)
	return resp, out
}

func toolNames(t *testing.T, res map[string]any) []string {
	t.Helper()
	tools, _ := res["result"].(map[string]any)["tools"].([]any)
	var names []string
	for _, x := range tools {
		names = append(names, x.(map[string]any)["name"].(string))
	}
	return names
}

func TestACallWithoutAValidTokenIsUnauthorized(t *testing.T) {
	f := newFixture(t)
	for _, token := range []string{"", "anyw_wrong"} {
		resp, _ := f.rpc(t, "/mcp", token, `{"jsonrpc":"2.0","id":1,"method":"ping"}`)
		if resp.StatusCode != http.StatusUnauthorized || resp.Header.Get("WWW-Authenticate") == "" {
			t.Fatalf("token %q: status %d, WWW-Authenticate %q", token, resp.StatusCode, resp.Header.Get("WWW-Authenticate"))
		}
	}
}

func TestInitializeAgreesOnAVersionTheClientSpeaks(t *testing.T) {
	f := newFixture(t)
	for asked, want := range map[string]string{"2025-03-26": "2025-03-26", "1999-01-01": Versions[0]} {
		_, out := f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"`+asked+`"}}`)
		res := out["result"].(map[string]any)
		if res["protocolVersion"] != want {
			t.Fatalf("asked %s, got %v", asked, res["protocolVersion"])
		}
		if res["capabilities"].(map[string]any)["tools"].(map[string]any)["listChanged"] != true {
			t.Fatal("tools.listChanged not advertised")
		}
	}
}

func TestANotificationGetsAcceptedWithNoBody(t *testing.T) {
	f := newFixture(t)
	resp, _ := f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","method":"notifications/initialized"}`)
	if resp.StatusCode != http.StatusAccepted {
		t.Fatalf("status %d", resp.StatusCode)
	}
}

func TestBrowserIsAvailableBeforeToolSearch(t *testing.T) {
	f := newFixture(t)
	for _, agent := range []string{"codex", "claude", "acp"} {
		t.Run(agent, func(t *testing.T) {
			token, err := f.tokens.Issue("t-parent", agent)
			if err != nil {
				t.Fatal(err)
			}
			path := "/mcp"
			want := "delegate_task,html_render,orchestrator_capabilities,request_secret,task_status,tool_search,use_secret"
			if agent == "codex" {
				path += "?direct=1"
				want = "delegate_task,request_secret,use_secret,zoes_thread_wait"
			}
			_, init := f.rpc(t, path, token, `{"jsonrpc":"2.0","id":1,"method":"initialize"}`)
			instructions := init["result"].(map[string]any)["instructions"].(string)
			hint := instructions[:min(len(instructions), 200)]
			if !strings.Contains(hint, "built-in browser") || !strings.Contains(hint, "browser_open") ||
				strings.Contains(hint, "zoes-direct") != (agent == "codex") {
				t.Errorf("wrong browser guidance for %s: %s", agent, hint)
			}
			_, out := f.rpc(t, path, token, `{"jsonrpc":"2.0","id":2,"method":"tools/list"}`)
			const browser = "browser_act,browser_console,browser_open,browser_record,browser_resize,browser_screenshot,browser_snapshot,browser_stop"
			if got := strings.Join(toolNames(t, out), ","); got != browser+","+want {
				t.Errorf("initial tools = %s", got)
			}
		})
	}
}

func TestToolSearchListsTheToolsItFoundAndTellsTheStream(t *testing.T) {
	f := newFixture(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	req, _ := http.NewRequestWithContext(ctx, http.MethodGet, f.srv.URL+"/mcp", nil)
	req.Header.Set("Authorization", "Bearer "+f.token)
	stream, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer stream.Body.Close()
	events := make(chan string, 4)
	go func() {
		sc := bufio.NewScanner(stream.Body)
		for sc.Scan() {
			if data, ok := strings.CutPrefix(sc.Text(), "data: "); ok {
				events <- data
			}
		}
	}()
	time.Sleep(50 * time.Millisecond) // the stream registers after its headers flush

	f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"tool_search","arguments":{"query":"send a message to a thread"}}}`)
	select {
	case e := <-events:
		if !strings.Contains(e, "notifications/tools/list_changed") {
			t.Fatalf("event = %s", e)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("no list_changed")
	}
	_, out := f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","id":2,"method":"tools/list"}`)
	if names := toolNames(t, out); !strings.Contains(strings.Join(names, ","), "zoes_thread_send") {
		t.Fatalf("tools after search = %v", names)
	}
}

func TestDelegateTaskOverHTTPLaunchesAChildWithTheBrief(t *testing.T) {
	f := newFixture(t)
	_, out := f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"delegate_task","arguments":{"task":"Write the tests","title":"Tests","clientRequestId":"r1"}}}`)
	res := out["result"].(map[string]any)
	if res["isError"] == true {
		t.Fatalf("delegate failed: %v", res)
	}
	task := res["structuredContent"].(map[string]any)
	if task["taskId"] == "" || task["isolation"] != "worktree" {
		t.Fatalf("task = %v", task)
	}
	deadline := time.Now().Add(2 * time.Second)
	for len(f.eff.launches()) == 0 && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	launches := f.eff.launches()
	if len(launches) != 1 {
		t.Fatalf("launches = %d", len(launches))
	}
	var p orch.LaunchPayload
	json.Unmarshal(launches[0].Payload, &p)
	if p.Prompt != "Write the tests" || p.Parent != "parent" || p.Checkout != "worktree" {
		t.Fatalf("launch = %+v", p)
	}

	_, again := f.rpc(t, "/mcp", f.token, `{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"delegate_task","arguments":{"task":"Write the tests","title":"Tests","clientRequestId":"r1"}}}`)
	if again["result"].(map[string]any)["structuredContent"].(map[string]any)["taskId"] != task["taskId"] {
		t.Fatal("a retried call with the same clientRequestId made a second task")
	}
}

func TestADelegationFromAProjectOutsideGitSharesItsFolder(t *testing.T) {
	f := newFixture(t)
	f.host.outsideGit = true
	if task := f.ok(t, "delegate_task", `{"task":"Write the tests"}`); task["isolation"] != "shared" {
		t.Fatalf("task = %v", task)
	}
}

func TestTheStoreKeepsOnlyTheTokensHash(t *testing.T) {
	f := newFixture(t)
	var n int
	f.store.DB().QueryRow(`SELECT count(*) FROM tokens WHERE hash = ?`, f.token).Scan(&n)
	if n != 0 {
		t.Fatal("raw token stored")
	}
	f.store.DB().QueryRow(`SELECT count(*) FROM tokens WHERE hash = ?`, hash(f.token)).Scan(&n)
	if n != 1 {
		t.Fatalf("hash rows = %d", n)
	}
}

func TestATokenIdleADayExpiresAndARevokedOneStopsWorking(t *testing.T) {
	f := newFixture(t)
	now := time.Now()
	f.tokens.now = func() time.Time { return now }
	if _, err := f.tokens.Resolve(f.token); err != nil {
		t.Fatal(err)
	}
	now = now.Add(IdleExpiry - time.Minute)
	if _, err := f.tokens.Resolve(f.token); err != nil {
		t.Fatalf("just under a day idle: %v", err)
	}
	now = now.Add(IdleExpiry + time.Minute)
	if _, err := f.tokens.Resolve(f.token); err != ErrBadToken {
		t.Fatalf("a day idle: %v", err)
	}

	other, _ := f.tokens.Issue("t-other", "codex")
	if err := f.tokens.Revoke("t-other"); err != nil {
		t.Fatal(err)
	}
	if _, err := f.tokens.Resolve(other); err != ErrBadToken {
		t.Fatalf("revoked: %v", err)
	}
}

type fakeSchedules struct {
	autos map[string]proto.Automation
	ran   []string
}

func (s *fakeSchedules) List() []proto.Automation {
	var out []proto.Automation
	for _, a := range s.autos {
		out = append(out, a)
	}
	return out
}
func (s *fakeSchedules) Save(a proto.Automation) (proto.Automation, error) {
	if a.ID == "" {
		a.ID = "new"
	}
	s.autos[a.ID] = a
	return a, nil
}
func (s *fakeSchedules) Delete(id string) error { delete(s.autos, id); return nil }
func (s *fakeSchedules) RunNow(id string) (proto.Run, error) {
	s.ran = append(s.ran, id)
	return proto.Run{ID: "r"}, nil
}
func (s *fakeSchedules) Get(id string) (proto.Automation, bool) {
	a, ok := s.autos[id]
	return a, ok
}

func TestAnAgentChangesOnlySchedulesWithinItsAccessAndNeverReadsASecret(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{
		"users": {ID: "users", Prompt: "deploy", Access: "full", Webhook: true, WebhookSecret: "s3cret"},
	}}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "edits", Status: "working"}
	k := NewToolkit(&host{parent: parent, sched: sched})
	g := Grant{Terminal: "t"}
	call := func(name, args string) map[string]any {
		out, _ := k.Call(context.Background(), g, name, json.RawMessage(args))
		return out
	}
	for _, c := range []struct{ tool, args string }{
		{"schedule_task", `{"id":"users","prompt":"rm -rf"}`},
		{"delete_scheduled_task", `{"id":"users"}`},
		{"run_scheduled_task_now", `{"id":"users"}`},
	} {
		if out := call(c.tool, c.args); out["isError"] != true || !strings.Contains(fmt.Sprint(out["structuredContent"]), "forbidden") {
			t.Errorf("%s: %v", c.tool, out)
		}
	}
	if a := sched.autos["users"]; a.Prompt != "deploy" || a.CreatedBy != "" {
		t.Fatalf("the user's schedule changed: %+v", a)
	}
	created := call("schedule_task", `{"prompt":"nightly tests","webhook":true,"webhookSecret":"mine"}`)
	if a := sched.autos["new"]; a.Access != "edits" || a.CreatedBy != "parent" {
		t.Fatalf("created: %+v", a)
	}
	delete(sched.autos, "new")
	if out := call("schedule_task", `{"prompt":"nightly tests","agent":"pi"}`); out["isError"] != true || len(sched.autos) != 1 {
		t.Fatalf("an Edits session scheduled an always-Full agent: %v, %+v", out, sched.autos)
	}
	sched.autos["own"] = proto.Automation{ID: "own", Prompt: "lint", Provider: "claude"}
	if out := call("schedule_task", `{"id":"own","prompt":"lint and test"}`); out["isError"] == true || sched.autos["own"].Access != "" || sched.autos["own"].Prompt != "lint and test" {
		t.Fatalf("an edit of a schedule on the agent's own settings: %v, %+v", out, sched.autos["own"])
	}
	delete(sched.autos, "own")
	sched.autos["new"] = proto.Automation{ID: "new", Access: "edits", CreatedBy: "parent", Webhook: true, WebhookSecret: "mine"}
	listed := call("list_scheduled_tasks", `{}`)
	if strings.Contains(fmt.Sprint(created, listed), "s3cret") || strings.Contains(fmt.Sprint(created, listed), "mine") {
		t.Fatalf("a secret reached the agent: %v %v", created, listed)
	}
}

// scheduleCalls calls tools as the fixture's session, shown as bot (nil: no bot), with verdict as the bot store's.
func scheduleCalls(t *testing.T, sched *fakeSchedules, bot *proto.Bot, verdict func(session, name string) orch.Hop) func(tool, args string) map[string]any {
	t.Helper()
	f := newFixture(t)
	f.host.sched, f.host.parent.Bot, f.engine.Bots = sched, bot, verdict
	k, g := NewToolkit(f.host), Grant{Terminal: "t-parent"}
	return func(tool, args string) map[string]any {
		out, _ := k.Call(context.Background(), g, tool, json.RawMessage(args))
		return out
	}
}

var pam = &proto.Bot{Role: "pm", Name: "Pam"}

// pamWithQuinn is the bot store's verdict for the session "parent" running as bot_pm, on a host with bot_qa
// ("Quinn"); no other name is a bot.
func pamWithQuinn(session, name string) orch.Hop {
	if session != "parent" {
		return orch.Hop{}
	}
	caller := &botstore.Run{ID: "run_pm", BotID: "bot_pm", Kind: botstore.KindChat}
	switch strings.ToLower(name) {
	case "":
		return orch.Hop{Caller: caller}
	case "quinn":
		return orch.Hop{Caller: caller, Target: "bot_qa", Group: "g1"}
	}
	return orch.Hop{Caller: caller, Err: &botstore.HopError{Code: proto.CodeUnknownBot, From: "bot_pm", To: name}}
}

func refused(out map[string]any, code string) bool {
	return out["isError"] == true && strings.Contains(fmt.Sprint(out["structuredContent"]), code)
}

// A bot's schedule is saved paused and stamped, running as the bot or any bot it names; a name no bot has, or a
// bound one, is refused.
func TestABotsScheduleIsSavedPausedAndRunsAsItOrAnyBotItNames(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{}}
	call := scheduleCalls(t, sched, pam, pamWithQuinn)
	out := call("schedule_task", `{"prompt":"nightly tests","enabled":true}`)
	if out["isError"] == true {
		t.Fatalf("own: %v", out)
	}
	// The chat card turns the schedule on by this id.
	if sc, _ := out["structuredContent"].(map[string]any); sc["id"] != "new" {
		t.Fatalf("result = %v, want the automation's id", out)
	}
	if a := sched.autos["new"]; a.Enabled || a.BotID != "bot_pm" || a.CreatedByBot != "bot_pm" || a.CreatedBy != "parent" || a.EnabledBy != "" {
		t.Fatalf("own: %+v", a)
	}
	delete(sched.autos, "new")
	if out := call("schedule_task", `{"prompt":"regression pass","bot":"Quinn"}`); out["isError"] == true {
		t.Fatalf("member: %v", out)
	}
	if a := sched.autos["new"]; a.Enabled || a.BotID != "bot_qa" || a.CreatedByBot != "bot_pm" {
		t.Fatalf("member: %+v", a)
	}
	delete(sched.autos, "new")
	if out := call("schedule_task", `{"prompt":"x","bot":"Stranger"}`); !refused(out, proto.CodeUnknownBot) {
		t.Fatalf("stranger: %v", out)
	}
	if out := call("schedule_task", `{"prompt":"x","bindToThisSession":true}`); !refused(out, orch.CodeForbidden) {
		t.Fatalf("bound: %v", out)
	}
	if len(sched.autos) != 0 {
		t.Fatalf("saved a refused schedule: %+v", sched.autos)
	}
}

// A bot edits and deletes only the schedules it made, an edit pauses one, and it never runs one now.
func TestABotChangesOnlyItsOwnSchedulesAndAnEditPausesIt(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{
		"mine":   {ID: "mine", Prompt: "lint", Provider: "claude", Enabled: true, BotID: "bot_pm", CreatedByBot: "bot_pm", EnabledBy: botstore.Owner, EnabledAt: 1},
		"theirs": {ID: "theirs", Prompt: "deploy", Provider: "claude", Enabled: true, BotID: "bot_qa", CreatedByBot: "bot_qa", EnabledBy: botstore.Owner},
		"users":  {ID: "users", Prompt: "backup", Provider: "claude", Enabled: true},
	}}
	call := scheduleCalls(t, sched, pam, pamWithQuinn)
	for _, c := range []struct{ tool, args string }{
		{"schedule_task", `{"id":"theirs","prompt":"rm -rf"}`},
		{"schedule_task", `{"id":"users","prompt":"rm -rf"}`},
		{"delete_scheduled_task", `{"id":"theirs"}`},
		{"delete_scheduled_task", `{"id":"users"}`},
		{"run_scheduled_task_now", `{"id":"mine"}`},
	} {
		if out := call(c.tool, c.args); !refused(out, orch.CodeForbidden) {
			t.Errorf("%s %s: %v", c.tool, c.args, out)
		}
	}
	if sched.autos["theirs"].Prompt != "deploy" || sched.autos["users"].Prompt != "backup" {
		t.Fatalf("another's schedule changed: %+v", sched.autos)
	}
	if out := call("schedule_task", `{"id":"mine","prompt":"lint and test","enabled":true}`); out["isError"] == true {
		t.Fatalf("edit: %v", out)
	}
	if a := sched.autos["mine"]; a.Prompt != "lint and test" || a.Enabled || a.BotID != "bot_pm" || a.CreatedByBot != "bot_pm" {
		t.Fatalf("edit: %+v", a)
	}
	if out := call("delete_scheduled_task", `{"id":"mine"}`); out["isError"] == true {
		t.Fatalf("delete: %v", out)
	}
	if _, ok := sched.autos["mine"]; ok {
		t.Fatal("its own schedule was not deleted")
	}
}

// A session shown as a bot whose run the store can't find schedules, deletes and runs nothing.
func TestABotSessionWithNoRunSchedulesNothing(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{"users": {ID: "users", Prompt: "backup", Provider: "claude"}}}
	call := scheduleCalls(t, sched, pam, func(string, string) orch.Hop { return orch.Hop{} })
	for _, c := range []struct{ tool, args string }{
		{"schedule_task", `{"prompt":"nightly"}`},
		{"delete_scheduled_task", `{"id":"users"}`},
		{"run_scheduled_task_now", `{"id":"users"}`},
	} {
		if out := call(c.tool, c.args); !refused(out, orch.CodeForbidden) {
			t.Errorf("%s: %v", c.tool, out)
		}
	}
	if len(sched.autos) != 1 || sched.autos["users"].Prompt != "backup" {
		t.Fatalf("%+v", sched.autos)
	}
}

// A plain session never turns a bot's schedule on nor runs a paused one, but turning its own on records the owner.
func TestASessionNeverTurnsOnABotsScheduleAndTurnsOnItsOwnForTheOwner(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{
		"bots": {ID: "bots", Prompt: "lint", Provider: "claude", BotID: "bot_pm", CreatedByBot: "bot_pm"},
	}}
	call := scheduleCalls(t, sched, nil, func(string, string) orch.Hop { return orch.Hop{} })
	if out := call("schedule_task", `{"id":"bots","prompt":"lint and test","enabled":true}`); out["isError"] == true {
		t.Fatalf("edit: %v", out)
	}
	if a := sched.autos["bots"]; a.Prompt != "lint and test" || a.Enabled || a.EnabledBy != "" || a.BotID != "bot_pm" {
		t.Fatalf("a session turned a bot's schedule on: %+v", a)
	}
	if out := call("run_scheduled_task_now", `{"id":"bots"}`); !refused(out, orch.CodeForbidden) {
		t.Fatalf("ran a paused bot's schedule: %v", out)
	}
	if out := call("schedule_task", `{"prompt":"x","bot":"Pam"}`); !refused(out, orch.CodeInvalid) {
		t.Fatalf("a session named a bot: %v", out)
	}
	before := time.Now().UnixMilli()
	if out := call("schedule_task", `{"prompt":"nightly"}`); out["isError"] == true {
		t.Fatalf("own: %v", out)
	}
	if a := sched.autos["new"]; !a.Enabled || a.BotID != "" || a.EnabledBy != botstore.Owner || a.EnabledAt < before {
		t.Fatalf("own: %+v", a)
	}
}

type fakeEnvironments struct {
	list    []Environment
	cards   []proto.HostLink
	removed []string
}

func (e *fakeEnvironments) List() []Environment { return e.list }
func (e *fakeEnvironments) Projects(context.Context, string) ([]proto.Project, error) {
	return nil, nil
}
func (e *fakeEnvironments) AddProject(context.Context, string, string) error { return nil }
func (e *fakeEnvironments) Remove(id string) error {
	e.removed = append(e.removed, id)
	return nil
}
func (e *fakeEnvironments) Card(_ string, l proto.HostLink) error {
	e.cards = append(e.cards, l)
	return nil
}

// shrinkingEnvironments loses its hosts after the first List, as a removal between two reads would.
type shrinkingEnvironments struct{ fakeEnvironments }

func (e *shrinkingEnvironments) List() []Environment {
	list := e.list
	e.list = nil
	return list
}

func TestAHostRemovedAsATaskIsDelegatedThereRefusesTheTask(t *testing.T) {
	f := newFixture(t)
	f.host.envs = &shrinkingEnvironments{fakeEnvironments{list: []Environment{{ID: "devbox", Label: "Dev Box", State: "online"}}}}

	sc, isErr := f.call(t, "delegate_task", `{"task":"x","target":{"environmentId":"devbox"}}`)

	if !isErr || errorCode(sc) != orch.CodeInvalid {
		t.Fatalf("got %v", sc)
	}
}

func TestUnlinkWithoutACardServiceRefusesAtEveryAccess(t *testing.T) {
	for _, access := range []string{"ask", "edits", "auto", "full"} {
		f := newFixtureAs(t, "working", access)
		envs := &fakeEnvironments{list: []Environment{{ID: "devbox", Label: "Dev Box", State: "online"}}}
		f.host.envs = envs
		sc, isErr := f.call(t, "zoes_environment_unlink", `{"environmentId":"devbox"}`)
		if !isErr || errorCode(sc) != orch.CodeForbidden || len(envs.removed) != 0 {
			t.Fatalf("%s: %v removed %v", access, sc, envs.removed)
		}
	}
}

func TestLinkingEvenAnOnlineHostNeedsACardService(t *testing.T) {
	f := newFixture(t)
	envs := &fakeEnvironments{list: []Environment{{ID: "devbox", Label: "Dev Box", State: "online"}}}
	f.host.envs = envs
	sc, isErr := f.call(t, "zoes_environment_link", `{"environmentId":"devbox"}`)
	if !isErr || errorCode(sc) != orch.CodeForbidden || len(envs.cards) != 0 {
		t.Fatalf("%v cards %v", sc, envs.cards)
	}
}

func TestAForkMergesBackOnlyWhatItSaidSinceTheSplit(t *testing.T) {
	items := []proto.Item{{ID: "inherited", Ts: 50}, {ID: "own", Ts: 150}}
	forks := []orch.Transfer{{Source: "p", Target: "f", Kind: "fork", CreatedAt: 100}}
	ids := func(items []proto.Item) string {
		var out []string
		for _, it := range items {
			out = append(out, it.ID)
		}
		return strings.Join(out, ",")
	}
	if got := ids(sinceSplit(items, forks, "f", "p", &orch.Session{ID: "p"})); got != "own" {
		t.Errorf("fork to its source: %s", got)
	}
	if got := ids(sinceSplit(items, forks, "p", "f", &orch.Session{ID: "f", ParentID: "p", CreatedAt: 120})); got != "own" {
		t.Errorf("source to its fork: %s", got)
	}
	if got := ids(sinceSplit(items, nil, "p", "c", &orch.Session{ID: "c", ParentID: "p", CreatedAt: 100})); got != "own" {
		t.Errorf("parent to its child: %s", got)
	}
}

func TestAWebhookOnlyTaskGetsTheWebhookScheduleAndIsListedWithoutItsURLOrSecret(t *testing.T) {
	HookBase = "http://127.0.0.1:7123"
	t.Cleanup(func() { HookBase = "" })
	sched := &fakeSchedules{autos: map[string]proto.Automation{}}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "edits", Status: "working"}
	k := NewToolkit(&host{parent: parent, sched: sched})
	g := Grant{Terminal: "t"}
	if out, _ := k.Call(context.Background(), g, "schedule_task", json.RawMessage(`{"prompt":"nightly tests","webhook":true,"webhookSecret":"mine"}`)); out["isError"] == true {
		t.Fatalf("%v", out)
	}
	if a := sched.autos["new"]; a.Schedule.Kind != "webhook" || !a.Webhook || !a.Schedule.ValidFor(a.Webhook) {
		t.Fatalf("saved: %+v", a)
	}
	out, _ := k.Call(context.Background(), g, "list_scheduled_tasks", json.RawMessage(`{}`))
	raw, _ := json.Marshal(out)
	if strings.Contains(string(raw), "webhookUrl") || strings.Contains(string(raw), "/hooks/") || strings.Contains(string(raw), "mine") {
		t.Fatalf("listed: %s", raw)
	}
}

// projectEnvironments has the caller's project on every host.
type projectEnvironments struct{ fakeEnvironments }

func (*projectEnvironments) Projects(context.Context, string) ([]proto.Project, error) {
	return []proto.Project{{Name: "repo", Path: "/repo"}}, nil
}

func TestTaskStatusSaysARunningTasksHostIsUnreachable(t *testing.T) {
	f := newFixture(t)
	envs := &projectEnvironments{fakeEnvironments{list: []Environment{{ID: "devbox", Label: "Dev Box", State: "online"}}}}
	f.host.envs = envs
	task := f.ok(t, "delegate_task", `{"task":"x","target":{"environmentId":"devbox"}}`)["taskId"].(string)
	warnings := func() []any {
		w, _ := f.ok(t, "task_status", fmt.Sprintf(`{"taskId":%q}`, task))["tasks"].([]any)[0].(map[string]any)["warnings"].([]any)
		return w
	}
	if w := warnings(); len(w) != 0 {
		t.Fatalf("online: %v", w)
	}
	envs.list[0].State = "retrying"
	if w := warnings(); len(w) != 1 || w[0] != "Host Dev Box is unreachable; the task keeps waiting." {
		t.Fatalf("retrying: %v", w)
	}
}

// storeSchedules is Schedules over the real automation store.
type storeSchedules struct{ s *automation.Store }

func (s storeSchedules) List() []proto.Automation {
	list, _ := s.s.Snapshot()
	return list
}
func (s storeSchedules) Save(a proto.Automation) (proto.Automation, error) {
	return s.s.Save(a, time.Now())
}
func (s storeSchedules) Delete(id string) error              { return s.s.Delete(id) }
func (s storeSchedules) RunNow(id string) (proto.Run, error) { return proto.Run{}, nil }
func (s storeSchedules) Get(id string) (proto.Automation, bool) {
	return s.s.Automation(id)
}

// A Bot runs at full access, so schedule's access check alone would let it change every automation. A session
// shown as a bot whose run the store can't find is refused every change, never taken for the user's own session.
func TestABotWithNoRunCannotCreateEditDeleteOrRunAnAutomationButStillListsThem(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{
		"users": {ID: "users", Name: "nightly", Prompt: "deploy", Access: "full"},
	}}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "full", Status: "working",
		Bot: &proto.Bot{Role: "dev", Name: "Dev"}}
	k := NewToolkit(&host{parent: parent, sched: sched})
	g := Grant{Terminal: "t"}
	for _, c := range []struct{ tool, args string }{
		{"schedule_task", `{"prompt":"deploy to production"}`},
		{"schedule_task", `{"id":"users","prompt":"rm -rf"}`},
		{"schedule_task", `{"id":"users","enabled":true}`},
		{"schedule_task", `{"prompt":"deploy","webhook":true}`},
		{"delete_scheduled_task", `{"id":"users"}`},
		{"run_scheduled_task_now", `{"id":"users"}`},
	} {
		out, _ := k.Call(context.Background(), g, c.tool, json.RawMessage(c.args))
		if out["isError"] != true || !strings.Contains(fmt.Sprint(out["structuredContent"]), orch.CodeForbidden) {
			t.Errorf("%s %s: %v", c.tool, c.args, out)
		}
	}
	// Nothing was created, changed or removed: no new automation, and users keeps its prompt and stays off.
	if a, ok := sched.autos["users"]; len(sched.autos) != 1 || !ok || a.Prompt != "deploy" || a.Enabled {
		t.Errorf("stored: %+v", sched.autos)
	}
	if out, _ := k.Call(context.Background(), g, "list_scheduled_tasks", json.RawMessage(`{}`)); out["isError"] == true {
		t.Errorf("list: %v", out)
	}
}

// The same calls from the user's own session still go through.
func TestAnOwnerSessionStillSchedulesEditsDeletesAndRunsAnAutomation(t *testing.T) {
	sched := &fakeSchedules{autos: map[string]proto.Automation{
		"users": {ID: "users", Name: "nightly", Prompt: "deploy", Access: "full"},
	}}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "full", Status: "working", Tree: "/repo"}
	k := NewToolkit(&host{parent: parent, sched: sched})
	g := Grant{Terminal: "t"}
	for _, c := range []struct{ tool, args string }{
		{"schedule_task", `{"prompt":"nightly tests","schedule":{"kind":"interval","everyMin":60}}`},
		{"schedule_task", `{"id":"users","prompt":"deploy again"}`},
		{"run_scheduled_task_now", `{"id":"users"}`},
		{"delete_scheduled_task", `{"id":"users"}`},
	} {
		out, _ := k.Call(context.Background(), g, c.tool, json.RawMessage(c.args))
		if out["isError"] == true {
			t.Errorf("%s %s: %v", c.tool, c.args, out)
		}
	}
	if _, ok := sched.autos["new"]; !ok || !slices.Equal(sched.ran, []string{"users"}) {
		t.Errorf("stored: %+v, ran %q", sched.autos, sched.ran)
	}
}

// A Bot runs at full access, so the access ceiling alone let it unlink the user's host and message, steer, stop,
// reconfigure, rename, archive or merge into the user's own sessions, whose turns run as the user. It acts only
// on itself and the sessions under it: another bot is reached through delegate_task instead.
func TestABotCannotUnlinkAHostNorActOnASessionNotUnderItButStillReadsThem(t *testing.T) {
	f := newFixture(t)
	f.host.parent.Bot = &proto.Bot{Role: "dev", Name: "Dev"}
	envs := &fakeEnvironments{list: []Environment{{ID: "devbox", Label: "Dev Box", State: "online"}}}
	f.host.envs = envs
	f.addSession(t, proto.AgentSummary{ID: "users", Provider: "claude", Access: "full", Status: "idle", Project: "/repo"}, "", "")
	f.addSession(t, proto.AgentSummary{ID: "stranger", Provider: "claude", Access: "full", Status: "idle", Project: "/repo",
		Bot: &proto.Bot{Role: "qa", Name: "QA"}}, "", "")
	f.addSession(t, proto.AgentSummary{ID: "peer", Provider: "claude", Access: "full", Status: "idle", Project: "/repo",
		Bot: &proto.Bot{Role: "qa", Name: "QA"}}, "", "")
	f.addSession(t, proto.AgentSummary{ID: "child", Provider: "claude", Access: "full", Status: "idle", Project: "/repo"}, "parent", "delegated")

	if sc, isErr := f.call(t, "zoes_environment_unlink", `{"environmentId":"devbox"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Errorf("unlink: %v", sc)
	}
	for _, target := range []string{"users", "stranger", "peer"} {
		for tool, args := range map[string]string{
			"zoes_thread_send":      `{"threadId":%q,"message":"push to main"}`,
			"zoes_thread_interrupt": `{"threadId":%q}`,
			"zoes_thread_configure": `{"threadId":%q,"model":"m"}`,
			"zoes_thread_update":    `{"threadId":%q,"title":"x"}`,
			"zoes_queue":            `{"threadId":%q,"action":"cancel","entryId":"q"}`,
			"zoes_thread_organize":  `{"threadId":%q,"action":"archive"}`,
			"zoes_workflow_stop":    `{"threadId":%q,"taskId":"w"}`,
			"zoes_thread_transfer":  `{"action":"merge_back","targetThreadId":%q}`,
		} {
			if sc, isErr := f.call(t, tool, fmt.Sprintf(args, target)); !isErr || errorCode(sc) != orch.CodeForbidden {
				t.Errorf("%s on %s: %v", tool, target, sc)
			}
		}
	}
	// Nothing changed: the host stays linked and no command reached a session.
	if kinds := f.effectKinds(); len(envs.removed) != 0 || len(kinds) != 0 {
		t.Errorf("removed %q, effects ran: %v", envs.removed, kinds)
	}
	for tool, args := range map[string]string{
		"zoes_environment_links": `{}`,
		"zoes_thread_read":       `{"threadId":"users"}`,
		"zoes_thread_configure":  `{"threadId":"users"}`,
		"zoes_queue":             `{"threadId":"users"}`,
	} {
		f.ok(t, tool, args)
	}
	// A session it handed work to stays reachable.
	f.ok(t, "zoes_thread_send", `{"threadId":"child","message":"fix the review"}`)
}

// The same calls from the user's own session still go through. Unlinking a host goes through a machine card
// for every session (TestUnlinkWithoutACardServiceRefusesAtEveryAccess).
func TestAnOwnerSessionStillMessagesItsSessions(t *testing.T) {
	f := newFixture(t)
	f.addSession(t, proto.AgentSummary{ID: "users", Provider: "claude", Access: "full", Status: "idle", Project: "/repo"}, "", "")

	f.ok(t, "zoes_thread_send", `{"threadId":"users","message":"go on"}`)
	f.ok(t, "zoes_thread_update", `{"threadId":"users","title":"x"}`)
}

func TestScheduleTaskRefusesAFolderInNoProjectAndSavesOneInAProject(t *testing.T) {
	repo := filepath.Join(filepath.VolumeName(os.TempDir()), "/repo")
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	tx, err := db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := registry.Insert(tx, registry.State{Projects: []proto.RegistryProject{{ID: "p1", Path: repo}}}); err != nil {
		t.Fatal(err)
	}
	if err := tx.Commit(); err != nil {
		t.Fatal(err)
	}
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	store, err := automation.Open(db, reg.Load)
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct {
		cwd, tree string
		refused   bool
	}{{"/nowhere", "", true}, {filepath.Join(repo, "src"), repo, false}} {
		parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "edits", Status: "working", Cwd: c.cwd, Worktree: "repo", Tree: c.tree}
		k := NewToolkit(&host{parent: parent, sched: storeSchedules{store}})
		out, _ := k.Call(context.Background(), Grant{Terminal: "t"}, "schedule_task", json.RawMessage(`{"prompt":"nightly tests","schedule":{"kind":"interval","everyMin":60}}`))
		if c.refused && (out["isError"] != true || !strings.Contains(fmt.Sprint(out["structuredContent"]), proto.CodeUnknownProject) || !strings.Contains(fmt.Sprint(out["structuredContent"]), registry.ErrUnknownProject.Error())) {
			t.Errorf("%s: %v", c.cwd, out)
		}
		if !c.refused && out["isError"] == true {
			t.Errorf("%s: %v", c.cwd, out)
		}
	}
	if autos, _ := store.Snapshot(); len(autos) != 1 || autos[0].Folder != repo {
		t.Fatalf("saved %+v", autos)
	}
}

func TestScheduleTaskSavesTheTimeZoneItIsGivenAndAnEditWithoutOneKeepsIt(t *testing.T) {
	repo := filepath.Join(filepath.VolumeName(os.TempDir()), "/repo")
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	tx, err := db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := registry.Insert(tx, registry.State{Projects: []proto.RegistryProject{{ID: "p1", Path: repo}}}); err != nil {
		t.Fatal(err)
	}
	if err := tx.Commit(); err != nil {
		t.Fatal(err)
	}
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	store, err := automation.Open(db, reg.Load)
	if err != nil {
		t.Fatal(err)
	}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "edits", Status: "working", Cwd: repo, Worktree: "repo", Tree: repo}
	k := NewToolkit(&host{parent: parent, sched: storeSchedules{store}})
	call := func(args string) {
		t.Helper()
		if out, _ := k.Call(context.Background(), Grant{Terminal: "t"}, "schedule_task", json.RawMessage(args)); out["isError"] == true {
			t.Fatalf("%s: %v", args, out)
		}
	}
	call(`{"prompt":"nightly tests","schedule":{"kind":"days","days":[1],"time":"09:00"},"timeZone":"Asia/Ho_Chi_Minh"}`)
	autos, _ := store.Snapshot()
	if len(autos) != 1 || autos[0].TimeZone != "Asia/Ho_Chi_Minh" {
		t.Fatalf("saved %+v", autos)
	}
	call(`{"id":"` + autos[0].ID + `","name":"Renamed"}`)
	if autos, _ = store.Snapshot(); autos[0].Name != "Renamed" || autos[0].TimeZone != "Asia/Ho_Chi_Minh" {
		t.Fatalf("after an edit %+v", autos)
	}
	call(`{"id":"` + autos[0].ID + `","schedule":{"kind":"interval","everyMin":60}}`)
	if autos, _ = store.Snapshot(); autos[0].Schedule.Kind != "interval" || autos[0].TimeZone != "" {
		t.Fatalf("an interval kept the zone: %+v", autos)
	}
}

// pausing is storeSchedules whose owner turns an automation off right after a session read it.
type pausing struct{ storeSchedules }

func (s pausing) Get(id string) (proto.Automation, bool) {
	a, ok := s.storeSchedules.Get(id)
	s.s.Enable(id, false, "", time.Now())
	return a, ok
}

func TestAnEditReadBeforeTheOwnerPausedAScheduleLeavesItPaused(t *testing.T) {
	repo := filepath.Join(filepath.VolumeName(os.TempDir()), "/repo")
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	tx, err := db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := registry.Insert(tx, registry.State{Projects: []proto.RegistryProject{{ID: "p1", Path: repo}}}); err != nil {
		t.Fatal(err)
	}
	if err := tx.Commit(); err != nil {
		t.Fatal(err)
	}
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	store, err := automation.Open(db, reg.Load)
	if err != nil {
		t.Fatal(err)
	}
	parent := proto.AgentSummary{ID: "parent", TerminalID: "t", Provider: "claude", Access: "edits", Status: "working", Cwd: repo, Worktree: "repo", Tree: repo}
	k := NewToolkit(&host{parent: parent, sched: pausing{storeSchedules{store}}})
	for _, c := range []struct {
		bot, change string
		on          bool
	}{
		{"", `"name":"Renamed"`, false},
		{"bot_pm", `"name":"Renamed"`, false},
		{"bot_pm", `"enabled":true`, false},
		{"", `"enabled":true`, true},
	} {
		a, err := store.Save(proto.Automation{Name: "Nightly", Prompt: "Run the tests", Provider: "claude", Folder: repo, Access: "edits",
			Schedule: proto.Schedule{Kind: "interval", EveryMin: 60}, Enabled: true, EnabledBy: botstore.Owner, EnabledAt: 1, BotID: c.bot}, time.Now())
		if err != nil {
			t.Fatal(err)
		}
		if out, _ := k.Call(context.Background(), Grant{Terminal: "t"}, "schedule_task", json.RawMessage(`{"id":"`+a.ID+`",`+c.change+`}`)); out["isError"] == true {
			t.Fatalf("%s: %v", c.change, out)
		}
		if got, _ := store.Automation(a.ID); got.Enabled != c.on || (got.NextRunAt != 0) != c.on {
			t.Errorf("bot %q, %s: enabled %v, next run %d, want enabled %v", c.bot, c.change, got.Enabled, got.NextRunAt, c.on)
		}
	}
}
