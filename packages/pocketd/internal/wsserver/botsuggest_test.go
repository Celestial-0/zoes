package wsserver

import (
	"slices"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

func suggestionIDs(ss []proto.Suggestion) []string {
	out := make([]string, len(ss))
	for i, s := range ss {
		out[i] = s.ID
	}
	return out
}

var reviewer = botstore.Bot{ID: "bot_a", Reviews: true}

func anyWorker(string) bool { return true }

// A worker that failed, with nothing but the local orchestrator to go on, is a suggestion that names the failure and
// links to the worker's log and session; one whose run is in no project of the bot's is none, and one that never
// started a session still is.
func TestAFailedWorkerInTheBotsProjectsIsASuggestionThatLinksToItsLog(t *testing.T) {
	got := suggestions(activityInput{Bot: reviewer, Workers: []orch.Delegation{
		{TaskID: "w1", ParentID: "home", ChildID: "s1", Title: "Fix the login", Status: orch.TaskFailed, Error: "go test ./... exited 1", CreatedAt: 1, SettledAt: 5},
		{TaskID: "w2", ParentID: "other", ChildID: "s2", Title: "Elsewhere", Status: orch.TaskFailed, CreatedAt: 2, SettledAt: 6},
		{TaskID: "w3", ParentID: "third", Title: "Never started", Status: orch.TaskFailed, Error: "The session couldn't start", CreatedAt: 3, SettledAt: 4},
	}}, nil, func(agent string) bool { return agent == "s1" }, nil)
	want := []proto.Suggestion{
		{ID: "worker:w1", At: 5, Title: "Worker failed: Fix the login", Why: "go test ./... exited 1", AgentID: "s1", TaskID: "w1"},
		{ID: "worker:w3", At: 4, Title: "Worker failed: Never started", Why: "The session couldn't start", TaskID: "w3"},
	}
	if !slices.Equal(got, want) {
		t.Fatalf("suggestions = %+v, want %+v", got, want)
	}
}

// A bot the owner hasn't let review, or one paused, finds nothing, whatever failed.
func TestAPausedBotOrOneNotReviewingSuggestsNothing(t *testing.T) {
	failed := []orch.Delegation{{TaskID: "w1", ParentID: "home", Status: orch.TaskFailed, SettledAt: 5}}
	for name, b := range map[string]botstore.Bot{"reviews off": {ID: "bot_a"}, "paused": {ID: "bot_a", Reviews: true, Paused: true}} {
		if got := suggestions(activityInput{Bot: b, Workers: failed}, nil, anyWorker, nil); len(got) != 0 {
			t.Errorf("%s: %v", name, suggestionIDs(got))
		}
	}
}

// A later worker on the same work (thread and title) takes the failure over, and a later run of a wake that passed
// clears its failure; other work in the thread, or a thread whose last worker failed, still suggests.
func TestATakenOverOrPassingFailureSuggestsNothing(t *testing.T) {
	in := activityInput{Bot: reviewer,
		Workers: []orch.Delegation{
			{TaskID: "w1", ParentID: "thread1", Title: "Fix login", Status: orch.TaskFailed, CreatedAt: 10, SettledAt: 15},
			{TaskID: "w3", ParentID: "thread1", Title: "Fix login", Status: orch.TaskWorking, CreatedAt: 30},
			{TaskID: "w4", ParentID: "thread1", Title: "Update docs", Status: orch.TaskFailed, CreatedAt: 5, SettledAt: 8},
			{TaskID: "w5", ParentID: "thread1", Title: "Update docs", Status: orch.TaskCompleted, CreatedAt: 40, SettledAt: 41},
			{TaskID: "w6", ParentID: "thread1", Title: "Bump SDK", Status: orch.TaskFailed, CreatedAt: 2, SettledAt: 3},
			{TaskID: "w2", ParentID: "thread2", Status: orch.TaskFailed, CreatedAt: 20, SettledAt: 25},
		},
		Autos: []proto.Automation{{ID: "auto1", BotID: "bot_a", Name: "Nightly", Folder: "/w/app"}},
		Runs: []proto.Run{
			{ID: "r1", AutomationID: "auto1", Status: "failed", StartedAt: 1, FinishedAt: 2},
			{ID: "r2", AutomationID: "auto1", Status: "succeeded", StartedAt: 3, FinishedAt: 4},
			{ID: "r3", AutomationID: "auto1", Status: "skipped", StartedAt: 5},
		},
	}
	if got := suggestionIDs(suggestions(in, []string{"/w/app"}, anyWorker, nil)); !slices.Equal(got, []string{"worker:w2", "worker:w6"}) {
		t.Fatalf("suggestions = %v, want worker:w2 and worker:w6", got)
	}
	in.Runs = append(in.Runs, proto.Run{ID: "r4", AutomationID: "auto1", Status: "failed", StartedAt: 6, FinishedAt: 7, Why: "gh isn't signed in"})
	if got := suggestionIDs(suggestions(in, []string{"/w/app"}, anyWorker, nil)); !slices.Equal(got, []string{"worker:w2", "run:r4", "worker:w6"}) {
		t.Fatalf("after a failed run = %v", got)
	}
}

// The same evidence read twice is one suggestion each time; a dismissed one stays out through edits to its ticket, and
// a new failure, in a new session, is a new suggestion.
func TestADismissedSuggestionStaysOutUntilItsEvidenceChanges(t *testing.T) {
	in := activityInput{Bot: reviewer, Tickets: []proto.Ticket{
		{ID: "t1", Title: "Bump the SDK", FiledBy: "bot_a", Folder: "/w/app", State: proto.TicketLive, Status: proto.TicketFailed, AgentID: "s1", ChangedAt: 40},
	}}
	projects := []string{"/w/app"}
	first, again := suggestions(in, projects, anyWorker, nil), suggestions(in, projects, anyWorker, nil)
	if len(first) != 1 || !slices.Equal(first, again) {
		t.Fatalf("reads = %v then %v", first, again)
	}
	dismissed := map[string]bool{first[0].ID: true}
	in.Tickets[0].ChangedAt, in.Tickets[0].Title = 41, "Bump the SDK to 3.2"
	if got := suggestions(in, projects, anyWorker, dismissed); len(got) != 0 {
		t.Fatalf("dismissed still shows: %v", suggestionIDs(got))
	}
	in.Tickets[0].AgentID = "s2"
	if got := suggestionIDs(suggestions(in, projects, anyWorker, dismissed)); !slices.Equal(got, []string{"ticket:t1/s2"}) {
		t.Fatalf("after it failed again = %v", got)
	}
}

// A run or ticket outside the bot's Projects, another bot's, or a ticket closed or no longer failed, is no suggestion.
func TestOnlyFailuresInTheBotsProjectsAreSuggested(t *testing.T) {
	in := activityInput{Bot: reviewer,
		Tickets: []proto.Ticket{
			{ID: "in", FiledBy: "bot_a", Folder: "/w/app/sub", State: proto.TicketLive, Status: proto.TicketFailed, ChangedAt: 1},
			{ID: "near", FiledBy: "bot_a", Folder: "/w/app2", State: proto.TicketLive, Status: proto.TicketFailed, ChangedAt: 1},
			{ID: "other", FiledBy: "bot_b", Folder: "/w/app", State: proto.TicketLive, Status: proto.TicketFailed, ChangedAt: 1},
			{ID: "closed", FiledBy: "bot_a", Folder: "/w/app", State: proto.TicketClosed, Status: proto.TicketFailed, ChangedAt: 1},
			{ID: "working", FiledBy: "bot_a", Folder: "/w/app", State: proto.TicketLive, Status: proto.TicketWorking, ChangedAt: 1},
		},
		Autos: []proto.Automation{{ID: "out", BotID: "bot_a", Folder: "/elsewhere"}},
		Runs:  []proto.Run{{ID: "r1", AutomationID: "out", Status: "failed", StartedAt: 1}},
	}
	if got := suggestionIDs(suggestions(in, []string{"/w/app"}, anyWorker, nil)); !slices.Equal(got, []string{"ticket:in/"}) {
		t.Fatalf("suggestions = %v, want only ticket:in/", got)
	}
	if got := suggestions(in, nil, anyWorker, nil); len(got) != 0 {
		t.Fatalf("a bot with no Projects = %v", suggestionIDs(got))
	}
}
