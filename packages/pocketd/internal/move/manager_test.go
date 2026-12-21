package move

import (
	"context"
	"database/sql"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

func savedManager(t *testing.T) (*Manager, *job) {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	m, err := Open(db, nil)
	if err != nil {
		t.Fatal(err)
	}
	j := &job{View: proto.SessionMove{RequestID: "m1", AgentID: "a1", State: "waiting", Step: "packing"}, Checkpoint: "packing"}
	m.jobs["m1"] = j
	if err = m.saveLocked(j); err != nil {
		t.Fatal(err)
	}
	return m, j
}
func TestHeldMessagesSurviveAReopenAndTheirIDsDoNotDuplicate(t *testing.T) {
	m, _ := savedManager(t)
	for range 2 {
		held, err := m.Hold("a1", "p1", "go")
		if err != nil || !held {
			t.Fatal(held, err)
		}
	}
	restored, err := Open(m.db, nil)
	if err != nil {
		t.Fatal(err)
	}
	list := restored.List()
	if len(list.Moves) != 1 || len(list.Moves[0].Held) != 1 || list.Moves[0].Held[0].Text != "go" {
		t.Fatal(list)
	}
	if _, err = m.Hold("a1", "p1", "changed"); err == nil {
		t.Fatal("changed duplicate accepted")
	}
}
func TestCancellationUnlocksTheSourceAndKeepsHeldMessagesForDelivery(t *testing.T) {
	m, _ := savedManager(t)
	if _, err := m.Hold("a1", "p1", "go"); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m1", "cancel"); err != nil {
		t.Fatal(err)
	}
	if held, err := m.Hold("a1", "p2", "still here"); held || err != nil {
		t.Fatal(held, err)
	}
	if len(m.List().Moves) != 0 || !hasUndelivered(m.snapshot("m1")) {
		t.Fatal("cancelled message lost")
	}
}
func TestCancellingAFailedMoveDropsItFromTheList(t *testing.T) {
	m, j := savedManager(t)
	j.View.State, j.View.Reason = "failed", "offline"
	if err := m.saveLocked(j); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m1", "cancel"); err != nil {
		t.Fatal(err)
	}
	if len(m.List().Moves) != 0 {
		t.Fatal(m.List())
	}
}

type deliveryRuntime struct {
	Runtime
	delivered []string
}

func (r *deliveryRuntime) Guard(context.Context, string, string, string) ([]proto.MoveHeld, error) {
	return nil, nil
}
func (r *deliveryRuntime) Deliver(_ context.Context, _, id, _ string) error {
	r.delivered = append(r.delivered, id)
	return nil
}

func TestHeldPromptResendsStayAcknowledgedAfterCancellationOrFailure(t *testing.T) {
	for _, state := range []string{"cancelled", "failed"} {
		t.Run(state, func(t *testing.T) {
			m, _ := savedManager(t)
			if held, err := m.Hold("a1", "prompt:client:p1", "go"); !held || err != nil {
				t.Fatal(held, err)
			}
			if err := m.update("m1", func(j *job) { j.View.State = state }); err != nil {
				t.Fatal(err)
			}
			r := &deliveryRuntime{}
			m.runtime = r
			for _, delivered := range []bool{false, true} {
				if delivered {
					if err := m.deliver(t.Context(), m.snapshot("m1")); err != nil {
						t.Fatal(err)
					}
				}
				resumed, err := Open(m.db, r)
				if err != nil {
					t.Fatal(err)
				}
				if held, err := resumed.Hold("a1", "prompt:client:p1", "go"); !held || err != nil {
					t.Errorf("resend escaped to normal prompt delivery (delivered=%v): held=%v, %v", delivered, held, err)
				}
				if held, err := resumed.Hold("a1", "prompt:client:p1", "changed"); !held || err == nil {
					t.Errorf("changed duplicate accepted: held=%v, %v", held, err)
				}
				if held, err := resumed.Hold("a1", "prompt:client:p2", "new"); held || err != nil {
					t.Errorf("new prompt blocked: held=%v, %v", held, err)
				}
			}
			if len(r.delivered) != 1 || r.delivered[0] != "move-message:m1:prompt:client:p1" {
				t.Fatal(r.delivered)
			}
		})
	}
}
func TestAMovingComposerIsLockedAndAFailureUnlocksIt(t *testing.T) {
	m, j := savedManager(t)
	j.View.State = "packing"
	if held, err := m.Hold("a1", "p1", "go"); !held || err == nil {
		t.Fatal(held, err)
	}
	j.View.State = "failed"
	j.Checkpoint = "sending"
	if held, err := m.Hold("a1", "p1", "go"); held || err != nil {
		t.Fatal(held, err)
	}
	if err := m.Change("m1", "retry"); err != nil {
		t.Fatal(err)
	}
	if m.snapshot("m1").View.State != "waiting" {
		t.Fatal("retry did not wait for the source")
	}
}

func TestARemoteSourceGuardSurvivesRestartAndFreezesNewTurns(t *testing.T) {
	m, _ := savedManager(t)
	if _, err := m.Guard(t.Context(), "remote-agent", "remote-move", "wait"); err != nil {
		t.Fatal(err)
	}
	if held, err := m.Hold("remote-agent", "p1", "new machine"); !held || err != nil {
		t.Fatal(held, err)
	}
	resumed, err := Open(m.db, nil)
	if err != nil {
		t.Fatal(err)
	}
	messages, err := resumed.Guard(t.Context(), "remote-agent", "remote-move", "freeze")
	if err != nil || len(messages) != 1 || messages[0].Text != "new machine" {
		t.Fatal(messages, err)
	}
	if held, err := resumed.Hold("remote-agent", "p2", "late"); !held || err == nil {
		t.Fatal(held, err)
	}
}

type retryRuntime struct{ Runtime }

func (retryRuntime) Name(string) (string, bool)               { return "destination", true }
func (retryRuntime) Checkpoint(context.Context, string) error { return nil }
func (retryRuntime) Source(context.Context, string) (Source, error) {
	return Source{Summary: proto.AgentSummary{Cwd: "/project", Provider: "claude"}, Project: "/project"}, nil
}

func TestAFailedMoveCannotRetryWhileAnotherMoveOwnsItsSource(t *testing.T) {
	m, j := savedManager(t)
	m.runtime = retryRuntime{}
	j.View.State, j.View.Reason = "failed", "offline"
	if err := m.saveLocked(j); err != nil {
		t.Fatal(err)
	}
	if err := m.Start(t.Context(), "m2", "a1", "destination", "", "", false); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m1", "retry"); err == nil {
		t.Error("retry accepted while another move owns the source")
	}
	for _, v := range m.List().Moves {
		if v.RequestID == "m1" && (v.State != "failed" || v.Reason != "offline") {
			t.Errorf("rejected retry changed the failed move: %+v", v)
		}
	}
	if err := m.Change("m2", "cancel"); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m1", "retry"); err != nil {
		t.Fatalf("retry after the competing move cancelled: %v", err)
	}
}

func reopened(t *testing.T, db *sql.DB) *Manager {
	t.Helper()
	m, err := Open(db, nil)
	if err != nil {
		t.Fatal(err)
	}
	return m
}

func TestAMoveKeepsItsOptionsAcrossARestartAndTellsNoFilesFromNoneChosen(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	m := reopened(t, db)
	m.runtime = retryRuntime{}
	if err := m.StartWith(t.Context(), "m1", "a1", "destination", "", "", false, Options{Files: []string{".env"}, Worktree: "/work/tree", Into: "/code/app"}); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m1", "cancel"); err != nil {
		t.Fatal(err)
	}
	if err := m.StartWith(t.Context(), "m2", "a1", "destination", "", "", false, Options{Files: []string{}}); err != nil {
		t.Fatal(err)
	}
	if err := m.Change("m2", "cancel"); err != nil {
		t.Fatal(err)
	}
	if err := m.StartWith(t.Context(), "m3", "a1", "destination", "", "", false, Options{}); err != nil {
		t.Fatal(err)
	}
	again := reopened(t, db)
	one, two, three := again.jobs["m1"], again.jobs["m2"], again.jobs["m3"]
	if one.Files == nil || len(*one.Files) != 1 || (*one.Files)[0] != ".env" || one.Worktree != "/work/tree" || one.Into != "/code/app" {
		t.Errorf("%+v", one)
	}
	if two.Files == nil || len(*two.Files) != 0 {
		t.Errorf("a move told to copy nothing lost that: %+v", two.Files)
	}
	if three.Files != nil || three.Worktree != "" || three.Into != "" {
		t.Errorf("a move told nothing gained options: %+v", three)
	}
}

func TestAMoveWithAnInvalidPathIsRefusedBeforeItStarts(t *testing.T) {
	m, _ := savedManager(t)
	m.runtime = retryRuntime{}
	for name, opts := range map[string]Options{
		"a relative worktree":   {Worktree: "work/tree"},
		"a worktree with ..":    {Worktree: "/work/../tree"},
		"a relative clone":      {Into: "code/app"},
		"a clone with ..":       {Into: "/code/../app"},
		"an absolute file":      {Files: []string{"/etc/passwd"}},
		"a file that goes up":   {Files: []string{"../secret"}},
		"a file with a colon":   {Files: []string{"c:/x"}},
		"an empty file name":    {Files: []string{""}},
		"a file with a NUL":     {Files: []string{"a\x00b"}},
		"a file with backslash": {Files: []string{`a\b`}},
	} {
		if err := m.StartWith(t.Context(), "m2", "a2", "destination", "", "", false, opts); err == nil {
			t.Errorf("%s: accepted", name)
		}
		if m.jobs["m2"] != nil {
			t.Fatalf("%s: started", name)
		}
	}
}

func TestAMovesWorktreeIsWhereItWasAskedOrUnderSharedByDefault(t *testing.T) {
	dst := &Host{Shared: "/home/me/.zoes"}
	asked := &job{View: proto.SessionMove{RequestID: "m1"}, Worktree: "/work/tree"}
	if got := worktreeFor(asked, dst, "/code/app"); got != "/work/tree" {
		t.Errorf("%s", got)
	}
	plain := &job{View: proto.SessionMove{RequestID: "m1"}}
	if got := worktreeFor(plain, dst, "/code/app"); got != "/home/me/.zoes/worktrees/app/move-m1" {
		t.Errorf("%s", got)
	}
}

type threadRuntime struct {
	Runtime
	source   Source
	src, dst *Host
	opened   []proto.LaunchSpec
}

func (r *threadRuntime) Source(context.Context, string) (Source, error) { return r.source, nil }
func (r *threadRuntime) Checkpoint(context.Context, string) error       { return nil }
func (r *threadRuntime) Host(_ context.Context, machine string) (*Host, error) {
	if machine == "host" {
		return r.dst, nil
	}
	return r.src, nil
}
func (r *threadRuntime) Name(string) (string, bool)                                  { return "Host", true }
func (r *threadRuntime) Boat(string) bool                                            { return false }
func (r *threadRuntime) Busy(context.Context, string) (bool, error)                  { return false, nil }
func (r *threadRuntime) Interrupt(context.Context, string) error                     { return nil }
func (r *threadRuntime) Configure(context.Context, string, proto.AgentSummary) error { return nil }
func (r *threadRuntime) Close(context.Context, string) error                         { return nil }
func (r *threadRuntime) Untrack(context.Context, string, string) error               { return nil }
func (r *threadRuntime) Guard(context.Context, string, string, string) ([]proto.MoveHeld, error) {
	return nil, nil
}
func (r *threadRuntime) Open(_ context.Context, _, _ string, spec proto.LaunchSpec) (string, error) {
	r.opened = append(r.opened, spec)
	return "new1", nil
}

func TestAThreadMovesIntoANewScratchFolderAndNeverIntoAProject(t *testing.T) {
	root, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	src := testHost(t, root+"/mac")
	env := func() []string {
		return append(os.Environ(), "HOME="+root+"/host", "GIT_CONFIG_COUNT=1", "GIT_CONFIG_KEY_0=init.defaultBranch", "GIT_CONFIG_VALUE_0=main")
	}
	dst := Local(root+"/host", root+"/host/.zoes", env)
	thread := src.Shared + "/sessions/calm-river"
	write(t, thread+"/notes.md", "one\n")
	git(t, root, "init", "-q", thread)
	git(t, thread, "add", "-A")
	git(t, thread, "commit", "-q", "-m", "one")
	write(t, thread+"/draft.md", "wip\n")
	taken := dst.Shared + "/sessions/calm-river"
	write(t, taken+"/theirs.md", "theirs\n")
	git(t, root, "init", "-q", taken)

	r := &threadRuntime{src: src, dst: dst, source: Source{Machine: "", Project: thread, Summary: proto.AgentSummary{Cwd: thread, Provider: "other", ChatOnly: true, Title: "Chạy report"}}}
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	m, err := Open(db, r)
	if err != nil {
		t.Fatal(err)
	}
	if err = m.StartWith(context.Background(), "m1", "a1", "host", "owner", "owner", true, Options{Into: dst.Home + "/code/Chạy report"}); err != nil {
		t.Fatal(err)
	}
	for range 10 {
		j := m.snapshot("m1")
		if j.View.State == "moved" || j.View.State == "failed" {
			break
		}
		if err = m.advance(context.Background(), j); err != nil {
			t.Fatal(err)
		}
	}
	j := m.snapshot("m1")
	want := dst.Shared + "/sessions/calm-river-2"
	if j.View.State != "moved" || j.Placed.Path != want || j.Placed.Project != want {
		t.Fatalf("%s %+v", j.View.State, j.Placed)
	}
	if len(r.opened) != 1 || r.opened[0].Project != want || r.opened[0].Checkout.Worktree != want || !r.opened[0].Chat {
		t.Fatalf("%+v", r.opened)
	}
	if git(t, want, "symbolic-ref", "--short", "HEAD") != "main" || !strings.Contains(git(t, want, "status", "--porcelain"), "?? draft.md") {
		t.Fatal("thread's work lost")
	}
	for _, gone := range []string{dst.Home + "/code", dst.Shared + "/worktrees"} {
		if _, err := os.Stat(gone); !os.IsNotExist(err) {
			t.Fatalf("%s made", gone)
		}
	}
	if entries, _ := os.ReadDir(taken); len(entries) != 2 {
		t.Fatal("another thread's folder touched")
	}
}

type refusedRuntime struct{ retryRuntime }

func (refusedRuntime) Guard(context.Context, string, string, string) ([]proto.MoveHeld, error) {
	return nil, &proto.Error{Message: "The agent exited 1", Detail: "mise ERROR Config files in /w/mise.toml are not trusted."}
}

func TestAFailedMoveShowsWhatTheAgentLastPrinted(t *testing.T) {
	m, err := Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), refusedRuntime{})
	if err != nil {
		t.Fatal(err)
	}
	updates, stop := m.Subscribe()
	defer stop()
	if err = m.Start(t.Context(), "m1", "a1", "destination", "", "", false); err != nil {
		t.Fatal(err)
	}
	go m.Run(t.Context())
	timeout := time.After(5 * time.Second)
	for m.snapshot("m1").View.State != "failed" {
		select {
		case <-updates:
		case <-timeout:
			t.Fatal("the move never failed")
		}
	}
	v := m.snapshot("m1").View
	if v.Reason != "The agent exited 1" || v.Detail != "mise ERROR Config files in /w/mise.toml are not trusted." {
		t.Fatalf("%+v", v)
	}
}

func TestRetryingAFailedMoveClearsWhatTheAgentLastPrinted(t *testing.T) {
	m, j := savedManager(t)
	j.View.State, j.View.Reason, j.View.Detail = "failed", "The agent exited 1", "mise ERROR not trusted"
	if err := m.Change("m1", "retry"); err != nil {
		t.Fatal(err)
	}
	if v := m.snapshot("m1").View; v.Reason != "" || v.Detail != "" {
		t.Fatalf("%+v", v)
	}
}
