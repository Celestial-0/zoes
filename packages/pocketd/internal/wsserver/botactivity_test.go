package wsserver

import (
	"fmt"
	"reflect"
	"slices"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

func ids(es []proto.ActivityEntry) []string {
	out := make([]string, len(es))
	for i, e := range es {
		out[i] = e.ID
	}
	return out
}

func entry(t *testing.T, es []proto.ActivityEntry, id string) proto.ActivityEntry {
	t.Helper()
	for _, e := range es {
		if e.ID == id {
			return e
		}
	}
	t.Fatalf("no entry %s in %v", id, ids(es))
	return proto.ActivityEntry{}
}

// Only the tickets this bot filed show, each by its Board id, and one deleted from the Board leaves its Activity.
func TestActivityHoldsTheTicketsThisBotFiledNewestFirst(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Tickets: []proto.Ticket{
		{ID: "t1", Title: "Old", FiledBy: "bot_a", State: proto.TicketTodo, ChangedAt: 10, Number: 1},
		{ID: "t2", Title: "Other bot's", FiledBy: "bot_b", State: proto.TicketTodo, ChangedAt: 30},
		{ID: "t3", Title: "Mine", FiledBy: "bot_a", State: proto.TicketLive, Status: proto.TicketFailed, ChangedAt: 20, Number: 3},
		{ID: "t4", Title: "Gone", FiledBy: "bot_a", State: proto.TicketClosed, ClosedWhy: proto.ClosedDeleted, ChangedAt: 40},
		{ID: "t5", Title: "Yours", State: proto.TicketTodo, ChangedAt: 50},
	}})
	if want := []string{"ticket:t3", "ticket:t1"}; !slices.Equal(ids(got), want) {
		t.Fatalf("entries = %v, want %v", ids(got), want)
	}
	if e := got[0]; e.Title != "Mine" || e.State != "live" || e.Status != "failed" || e.Number != 3 || e.TicketID != "t3" || e.At != 20 {
		t.Fatalf("ticket entry = %+v", e)
	}
}

// A wake's run reads as what woke it and how it ended; one not started yet is working, and one skipped isn't a run.
func TestARunOfTheBotsWakeSaysWhatWokeItAndHowItEnded(t *testing.T) {
	autos := []proto.Automation{{ID: "auto1", BotID: "bot_a"}, {ID: "hook", BotID: "bot_a", Webhook: true}, {ID: "mine", BotID: "bot_b"}}
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Autos: autos, Runs: []proto.Run{
		{ID: "r1", AutomationID: "auto1", Status: "succeeded", Trigger: "schedule", StartedAt: 100, FinishedAt: 160, Summary: "2 failures, filed #42", AgentID: "ag1"},
		{ID: "r2", AutomationID: "auto1", Status: "failed", Trigger: "schedule", StartedAt: 90, FinishedAt: 91, Why: "gh isn't signed in"},
		{ID: "r3", AutomationID: "auto1", Status: "running", Trigger: "manual", StartedAt: 110},
		{ID: "r4", AutomationID: "auto1", Status: "skipped", Trigger: "schedule", StartedAt: 80, Why: "Mac asleep"},
		{ID: "r5", AutomationID: "hook", Status: "succeeded", Trigger: "manual", StartedAt: 70},
		{ID: "r6", AutomationID: "mine", Status: "succeeded", Trigger: "schedule", StartedAt: 120},
		{ID: "r7", AutomationID: "auto1", Status: "cancelled", Trigger: "schedule", StartedAt: 60, Why: "Session closed"},
	}})
	if want := []string{"run:r3", "run:r1", "run:r2", "run:r5", "run:r7"}; !slices.Equal(ids(got), want) {
		t.Fatalf("entries = %v, want %v", ids(got), want)
	}
	if e := entry(t, got, "run:r1"); e.Title != "Woke on schedule: 2 failures, filed #42" || e.State != "done" || e.Trigger != "schedule" || e.EndedAt != 160 || e.AgentID != "ag1" || e.AutomationID != "auto1" {
		t.Errorf("done run = %+v", e)
	}
	if e := entry(t, got, "run:r2"); e.Title != "Woke on schedule: gh isn't signed in" || e.State != "failed" {
		t.Errorf("failed run = %+v", e)
	}
	if e := entry(t, got, "run:r3"); e.Title != "Ran now" || e.State != "working" || e.Trigger != "manual" || e.EndedAt != 0 {
		t.Errorf("run now = %+v", e)
	}
	if e := entry(t, got, "run:r5"); e.Title != "Woke on a webhook" || e.Trigger != "webhook" {
		t.Errorf("webhook run = %+v", e)
	}
	if e := entry(t, got, "run:r7"); e.State != "failed" {
		t.Errorf("cancelled run = %+v", e)
	}
}

// A ticket wake is a run of its own: working until its turn ends, then done or failed, with the ticket in its title.
func TestATicketWakeIsARunThatNamesTheTicketAndHowItEnded(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Wakes: []botstore.WakeRun{
		{ID: "w1", TicketNumber: 42, Change: botstore.WakeMerged, Agent: "home", StartedAt: 50, EndedAt: 98, Outcome: botstore.OutcomeDone, Summary: "main is green again"},
		{ID: "w2", TicketNumber: 43, Change: botstore.WakeFailed, Agent: "home", StartedAt: 60},
		{ID: "w3", TicketNumber: 44, Change: botstore.WakeClosed, Agent: "home", StartedAt: 40, EndedAt: 41, Outcome: botstore.OutcomeFailed, Summary: "Session closed"},
	}})
	if e := entry(t, got, "run:w1"); e.Title != "Woke because #42 merged: main is green again" || e.State != "done" || e.Trigger != "ticket" || e.AgentID != "home" || e.EndedAt != 98 || e.AutomationID != "" {
		t.Errorf("done wake = %+v", e)
	}
	if e := entry(t, got, "run:w2"); e.Title != "Woke because #43 failed" || e.State != "working" || e.EndedAt != 0 {
		t.Errorf("open wake = %+v", e)
	}
	if e := entry(t, got, "run:w3"); e.Title != "Woke because #44 closed: Session closed" || e.State != "failed" {
		t.Errorf("failed wake = %+v", e)
	}
}

// A hand-off is sent while the other bot works, answered with what it said once it did, and unanswered when its job
// failed or was cancelled.
func TestAHandoffIsSentThenAnsweredOrUnanswered(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Handoffs: []handoff{
		{ID: "k1", To: "Dep Review", Title: "Did Renovate PR #417 touch login?", Status: orch.TaskWorking, At: 3},
		{ID: "k2", To: "Dep Review", Title: "Is react-native pinned?", Status: orch.TaskCompleted, Summary: "only devDependencies  changed\n", At: 2},
		{ID: "k3", To: "Dep Review", Title: "Anything new?", Status: orch.TaskCancelled, At: 1},
	}})
	if e := entry(t, got, "handoff:k1"); e.Title != "Asked Dep Review: Did Renovate PR #417 touch login?" || e.State != "sent" || e.Detail != "" {
		t.Errorf("sent = %+v", e)
	}
	if e := entry(t, got, "handoff:k2"); e.State != "answered" || e.Detail != "only devDependencies changed" {
		t.Errorf("answered = %+v", e)
	}
	if e := entry(t, got, "handoff:k3"); e.State != "noanswer" {
		t.Errorf("unanswered = %+v", e)
	}
}

// A memory change reads as what happened to the fact and where it came from; only the latest change to a fact has its
// Undo, which is the history entry bot.memory.undo takes.
func TestAMemoryChangeCarriesItsUndoOnlyWhileItIsTheLatestToItsFact(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Memory: []botstore.MemoryEntry{
		{ID: "mch_2", FactID: "m1", Change: botstore.ChangeKept, Actor: botstore.ActorOwner, Text: "Never merge", Source: "home chat", At: 20, Undoable: true},
		{ID: "mch_1", FactID: "m1", Change: botstore.ChangeAdded, Actor: botstore.ActorBot, Text: "Never merge", Source: "run Dec 1 9:00", At: 10},
	}})
	if e := entry(t, got, "memory:mch_2"); e.Title != "Kept “Never merge”" || e.State != "kept" || e.Detail != "by you" || e.Undo != "mch_2" {
		t.Errorf("kept = %+v", e)
	}
	if e := entry(t, got, "memory:mch_1"); e.Title != "Remembered “Never merge”" || e.Detail != "from run Dec 1 9:00" || e.Undo != "" {
		t.Errorf("added = %+v", e)
	}
}

// The nightly tidy-up is one Memory row, titled by what it did, with the Undo that takes the whole of it back.
func TestATidyUpIsOneMemoryRowWithItsOwnUndo(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Memory: []botstore.MemoryEntry{
		{ID: "tdy_1", Change: botstore.ChangeTidied, Actor: botstore.ActorTidy, Text: "Tidied 12 lines: 3 merged, 9 moved to archive", At: 30, Undoable: true},
		{ID: "tdy_0", Change: botstore.ChangeTidied, Actor: botstore.ActorTidy, Text: "Tidied 2 lines: 1 merged", At: 10},
	}})
	if e := entry(t, got, "memory:tdy_1"); e.Title != "Tidied 12 lines: 3 merged, 9 moved to archive" || e.State != "tidied" || e.Detail != "nightly tidy-up" || e.Undo != "tdy_1" {
		t.Errorf("tidy-up = %+v", e)
	}
	if e := entry(t, got, "memory:tdy_0"); e.Undo != "" {
		t.Errorf("an earlier tidy-up = %+v", e)
	}
}

// Activity is newest first whatever made the entry, and holds at most the newest 200.
func TestActivityMixesWhatTheBotDidNewestFirstAndKeepsTwoHundred(t *testing.T) {
	var memory []botstore.MemoryEntry
	for i := range 150 {
		memory = append(memory, botstore.MemoryEntry{ID: fmt.Sprint("m", i), Change: botstore.ChangeAdded, Actor: botstore.ActorBot, Text: "x", At: int64(i * 2)})
	}
	var tickets []proto.Ticket
	for i := range 100 {
		tickets = append(tickets, proto.Ticket{ID: fmt.Sprint("t", i), FiledBy: "bot_a", ChangedAt: int64(1000 + i)})
	}
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Memory: memory, Tickets: tickets})
	if len(got) != proto.MaxActivity {
		t.Fatalf("%d entries, want %d", len(got), proto.MaxActivity)
	}
	if got[0].ID != "ticket:t99" || got[100].ID != "memory:m149" || got[len(got)-1].At != 100 {
		t.Fatalf("newest %s, then %s, oldest at %d", got[0].ID, got[100].ID, got[len(got)-1].At)
	}
}

// A bot with nothing yet has an empty list, not null, which clients refuse.
func TestActivityOfABotWithNothingYetIsAnEmptyList(t *testing.T) {
	if got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}}); got == nil || len(got) != 0 {
		t.Fatalf("entries = %#v, want an empty list", got)
	}
}

// pushedActivity is the next bot.activity the feed pushes that holds n entries, skipping the other lists.
func (h *botsHost) pushedActivity(n int) map[string]any {
	h.t.Helper()
	for range 60 {
		if m := h.p.recv(); m["type"] == "bot.activity" && m["id"] == nil && len(m["entries"].([]any)) == n {
			return m
		}
	}
	h.t.Fatal("no bot.activity pushed")
	return nil
}

// A conn that asked for a bot's activity is sent it again when the bot remembers a fact, and a bot that is gone is
// refused.
func TestAnAskedForActivityIsSentAgainWhenTheBotRemembersAFact(t *testing.T) {
	h := newBotsHost(t)
	h.ask("c1", map[string]any{"type": "bot.create", "name": "CI Watch"})
	id := h.bot("CI Watch").ID
	if m := h.ask("a1", map[string]any{"type": "bot.activity", "botId": id}); m["type"] != "bot.activity" || fmt.Sprint(m["entries"]) != "[]" {
		t.Fatalf("bot.activity = %v", m)
	}
	fact, _, err := h.store.Remember(id, "login.spec.ts is flaky", botstore.SourceRun, "run Dec 1 9:00", 5)
	if err != nil {
		t.Fatal(err)
	}
	pushed := h.pushedActivity(1)
	e := pushed["entries"].([]any)[0].(map[string]any)
	if e["id"] == nil || e["kind"] != "memory" || e["title"] != "Remembered “login.spec.ts is flaky”" || e["detail"] != "from run Dec 1 9:00" || e["undo"] == nil {
		t.Fatalf("entry = %v (fact %s)", e, fact.ID)
	}
	if m := h.ask("a2", map[string]any{"type": "bot.activity", "botId": "bot_gone"}); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("bot.activity of a gone bot = %v", m)
	}
}

// A run that found nothing reads as quiet, with the why it gave.
func TestARunThatFoundNothingIsQuietInActivity(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Autos: []proto.Automation{{ID: "auto1", BotID: "bot_a"}}, Runs: []proto.Run{
		{ID: "r1", AutomationID: "auto1", Status: "succeeded", Trigger: "schedule", StartedAt: 100, FinishedAt: 131, Quiet: true, Summary: "Main was green, nothing to file"},
	}})
	if e := entry(t, got, "run:r1"); e.State != proto.RunQuiet || e.Title != "Woke on schedule: Main was green, nothing to file" {
		t.Fatalf("entry = %+v", e)
	}
}

// A hand-off whose answer a rule wanted by a time is unanswered once that time has passed, and not before.
func TestAHandoffTheOtherBotDidNotAnswerInTimeReadsAsUnanswered(t *testing.T) {
	handoffs := []handoff{{ID: "k1", To: "CI Watch", Title: "A failing test", Status: orch.TaskWorking, At: 1, Due: 1000}}
	if e := entry(t, activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Handoffs: handoffs, Now: 1000}), "handoff:k1"); e.State != "sent" {
		t.Errorf("at the deadline = %+v", e)
	}
	if e := entry(t, activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Handoffs: handoffs, Now: 1001}), "handoff:k1"); e.State != "noanswer" {
		t.Errorf("past it = %+v", e)
	}
	handoffs[0].Due = 0
	if e := entry(t, activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"}, Handoffs: handoffs, Now: 1 << 40}), "handoff:k1"); e.State != "sent" {
		t.Errorf("with no rule = %+v", e)
	}
}

// A worker's line carries the facts its preamble quoted, with where each came from; another worker's carries none.
func TestAWorkerSaysWhichFactsItWasTold(t *testing.T) {
	got := activityEntries(activityInput{Bot: botstore.Bot{ID: "bot_a"},
		Workers:  []orch.Delegation{{TaskID: "t1", ChildID: "ag1", Title: "Fix the sidebar", Status: "completed"}, {TaskID: "t2", ChildID: "ag2", Title: "Bump", Status: "queued"}},
		Recalled: map[string][]botstore.Fact{"ag1": {{ID: "mem_1", Text: "Keep the sidebar left", Project: "p1", SourceKind: botstore.SourceChat, SourceLabel: "home chat"}}}})
	byID := map[string]proto.ActivityEntry{}
	for _, e := range got {
		byID[e.ID] = e
	}
	want := []proto.Recalled{{ID: "mem_1", Text: "Keep the sidebar left", Project: "p1", Source: proto.MemorySource{Kind: "chat", Label: "home chat"}}}
	if r := byID["worker:t1"].Recalled; !reflect.DeepEqual(r, want) {
		t.Fatalf("t1 recalled %+v", r)
	}
	if r := byID["worker:t2"].Recalled; r != nil {
		t.Fatalf("t2 recalled %+v", r)
	}
}
