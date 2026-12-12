package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/launch"
	"pocketd/internal/mcp"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

type webhookHost struct {
	mcp.Host
	parent proto.AgentSummary
	sched  mcp.Schedules
}

func (h webhookHost) SessionIn(string) (proto.AgentSummary, bool) { return h.parent, true }
func (h webhookHost) Schedules() mcp.Schedules                    { return h.sched }

// Engine is none: a plain session on a host with no orchestrator is no bot.
func (h webhookHost) Engine() *orch.Engine { return nil }
func (h webhookHost) Agents() []mcp.AgentKind {
	return []mcp.AgentKind{{ID: "claude", Installed: true, Parent: true, Access: proto.Accesses}}
}

func TestASessionCannotLearnOrGuessTheWebhookOfABroaderAutomation(t *testing.T) {
	repo := filepath.Join(filepath.VolumeName(os.TempDir()), "/repo")
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	tx, _ := db.Begin()
	if err := registry.Insert(tx, registry.State{Projects: []proto.RegistryProject{{ID: "p1", Path: repo}}}); err != nil {
		t.Fatal(err)
	}
	tx.Commit()
	reg, err := registry.Open(db)
	if err != nil {
		t.Fatal(err)
	}
	store, err := automation.Open(db, reg.Load)
	if err != nil {
		t.Fatal(err)
	}
	launched := make(chan proto.LaunchSpec, 4)
	sched := &automation.Scheduler{Store: store, Now: time.Now,
		Start: func(runID string, a proto.Automation) launch.Result {
			launched <- automation.Spec(a, runID)
			return launch.Result{Err: &launch.Failure{Code: "test", Message: "stop here"}}
		}}
	s := schedules{store: store, scheduler: sched}
	mcp.HookBase = "http://127.0.0.1:1"
	t.Cleanup(func() { mcp.HookBase = "" })

	call := func(parent proto.AgentSummary, tool, args string) string {
		out, _ := mcp.NewToolkit(webhookHost{parent: parent, sched: s}).Call(context.Background(), mcp.Grant{Terminal: "t"}, tool, json.RawMessage(args))
		raw, _ := json.Marshal(out)
		return string(raw)
	}
	full := proto.AgentSummary{ID: "full-sess", TerminalID: "t", Provider: "claude", Access: "full", Status: "working", Cwd: repo, Tree: repo}
	ask := proto.AgentSummary{ID: "ask-sess", TerminalID: "t", Provider: "claude", Access: "ask", Status: "working", Cwd: repo, Tree: repo}

	made := call(full, "schedule_task", `{"prompt":"deploy to prod","webhook":true}`)
	listed := call(ask, "list_scheduled_tasks", `{}`)
	list, _ := store.Snapshot()
	if len(list) != 1 {
		t.Fatalf("saved %d automations", len(list))
	}
	a := list[0]
	for name, seen := range map[string]string{"schedule_task": made, "list_scheduled_tasks": listed} {
		if strings.Contains(seen, "/hooks/") || strings.Contains(seen, a.ID+"/") {
			t.Errorf("%s showed a session the webhook: %s", name, seen)
		}
	}

	req := httptest.NewRequest(http.MethodPost, "/hooks/"+a.ID, strings.NewReader(`{}`))
	w := httptest.NewRecorder()
	hooks(s).ServeHTTP(w, req)
	if w.Code != http.StatusNotFound {
		t.Errorf("the id alone ran the automation: %d %s", w.Code, w.Body)
	}
	select {
	case spec := <-launched:
		t.Fatalf("a run launched at access %q without the webhook token", spec.Access)
	case <-time.After(200 * time.Millisecond):
	}
}
