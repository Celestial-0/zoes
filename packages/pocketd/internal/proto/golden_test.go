package proto

import (
	"bytes"
	"encoding/json"
	"flag"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/providers"
)

var update = flag.Bool("update", false, "rewrite testdata/golden")

func ptr[T any](v T) *T { return &v }

func summary() AgentSummary {
	return AgentSummary{ID: "a1", TerminalID: "t1", Title: "fix tests", Cwd: "/w", Provider: "claude", Status: "idle", Attached: true, Epoch: 1, MaxSeq: 3, ProviderSessionID: "s1", CreatedAt: 1, UpdatedAt: 2,
		Project: "pocket", Worktree: "pocket", MainWorktree: true, Branch: "main", TokensUsed: 48000, ContextWindow: 1000000, Origin: "desktop"}
}

func with(f func(*AgentSummary)) AgentSummary {
	s := summary()
	f(&s)
	return s
}

// providerInfos is every provider as agent.providers sends it, with codex not installed; claude runs bots with the
// guard, codex at ask.
func providerInfos() []ProviderInfo {
	bots := map[string]string{providers.Claude.ID: GuardHook, providers.Codex.ID: GuardAsk}
	var list []ProviderInfo
	for _, p := range providers.All {
		list = append(list, ProviderInfo{ID: p.ID, Available: p != &providers.Codex, Efforts: p.Efforts, Plan: p.Plan, NeverAsks: p.NeverAsks, Chat: p.Chat, Bots: bots[p.ID]})
	}
	return list
}

var serverGolden = map[string]any{
	"agent_handoff_preview": map[string]any{"type": "agent.handoff.preview", "id": "context-preview-1", "agentId": "a1", "preview": ContextPreview{Revision: "r1", Context: "User: Keep tests", Included: 1, Limit: 64000}},
	"stream_handoff":        NewAgentStream("a1", 2, Item{ID: "i4", Seq: 4, Ts: 13, Kind: "user", Text: "Continue", ContextChange: &ContextChange{FromProvider: "claude", ToProvider: "codex", From: "opus", To: "gpt-5", Bytes: 14, Edited: true}}),

	"hello_ok": NewHelloOK("h1", "mac", 3, []string{"pair.v1"}),
	"hello_ok_remote_control_state": func() HelloOK {
		version, caps, _ := Negotiate(Range{3, 3}, []string{CapRemoteControlState}, ServerCaps)
		return NewHelloOK("h1", "mac", version, caps)
	}(),
	"agent_list":          NewAgentList("l1", []AgentSummary{summary()}),
	"agent_list_push":     NewAgentList("", nil),
	"agent_update":        NewAgentUpdate(summary()),
	"agent_update_failed": NewAgentUpdate(with(func(s *AgentSummary) { s.Status, s.Failed, s.Error = "done", true, "API Error: 529 overloaded" })),
	"agent_update_compacting": NewAgentUpdate(with(func(s *AgentSummary) {
		s.Status, s.Compacting, s.Attached, s.ProviderSessionID = "working", true, false, ""
	})),
	"agent_update_restore_cleared": NewAgentUpdate(with(func(s *AgentSummary) { s.Status = "working" })),
	"agent_update_model":           NewAgentUpdate(with(func(s *AgentSummary) { s.Model, s.Effort, s.Access = "claude-opus-5-5", "high", "edits" })),
	"agent_update_options":         NewAgentUpdate(with(func(s *AgentSummary) { s.Options = map[string]string{"fast": "true"} })),
	"agent_update_provisional":     NewAgentUpdate(with(func(s *AgentSummary) { s.Provisional = true })),
	"agent_update_pinned":          NewAgentUpdate(with(func(s *AgentSummary) { s.Pinned = true })),
	"agent_update_remote_control":  NewAgentUpdate(with(func(s *AgentSummary) { s.RemoteURL = "https://claude.ai/code/session_01La8mPYSeyy7PpSsj7a8Yjq" })),
	"agent_update_activity":        NewAgentUpdate(with(func(s *AgentSummary) { s.Status, s.Activity = "needsYou", "Approve Bash: rm marker" })),
	"agent_update_account":         NewAgentUpdate(with(func(s *AgentSummary) { s.Account = "3f9a0c1b2d4e" })),
	"agent_update_switching":       NewAgentUpdate(with(func(s *AgentSummary) { s.Account = "3f9a0c1b2d4e"; s.Switching = "builtin" })),
	"agent_update_resets":          NewAgentUpdate(with(func(s *AgentSummary) { s.Resets, s.ProviderSessionID = 1, "s2" })),
	"agent_update_chat_only":       NewAgentUpdate(with(func(s *AgentSummary) { s.ChatOnly = true })),
	"agent_update_recap": NewAgentUpdate(with(func(s *AgentSummary) {
		s.Status, s.Recap = "done", Recap{Asked: "fix it", Read: 2, Edited: 1, Said: "Fixed."}
	})),
	"agent_update_goal": NewAgentUpdate(with(func(s *AgentSummary) {
		s.Status, s.Goal = "working", Goal{Objective: "tests pass", Status: "active", TokensUsed: 16510, TokenBudget: 50000}
	})),
	"agent_commands": NewAgentCommands("p9", "a1", []Command{
		{Name: "goal", Description: "Set a goal — keep working until the condition is met"},
		{Name: "review", Description: "Review a pull request", ArgumentHint: "<pr>"},
	}),
	"skills_list": NewSkillsList("s1", "claude", "3f9a0c1b2d4e", "/Users/me/dev/pocket", []Command{
		{Name: "fix-root-cause", Description: "Trace each symptom to its root cause"},
		{Name: "skill-creator:skill-creator", ArgumentHint: "<skill>"},
	}),
	"agent_btw":                NewAgentBtw("b1", "a1", "It reads the config once at start."),
	"agent_suggestion":         NewAgentSuggestion("s1", "a1", "Commit it and open a PR."),
	"agent_remote_control":     NewAgentRemoteControl("r1", "a1", "https://claude.ai/code/session_01La8mPYSeyy7PpSsj7a8Yjq"),
	"agent_remote_control_off": NewAgentRemoteControl("r2", "a1", ""),
	"agent_mcp": NewAgentMcp("m1", "a1", []McpServer{
		{Name: "fff", Status: "connected", Scope: "user"},
		{Name: "claude.ai Linear", Status: "needsAuth", Scope: "claude.ai"},
		{Name: "figma", Status: "failed", Scope: "user", Error: "spawn npx ENOENT"},
	}, ""),
	"agent_mcp_auth": NewAgentMcp("m2", "a1", []McpServer{{Name: "linear", Status: "needsAuth", Scope: "user"}}, "https://mcp.linear.app/authorize?state=s1"),
	"agent_list_restored": NewAgentList("l1", []AgentSummary{
		with(func(s *AgentSummary) { s.ID, s.Restore = "a1", RestoreResumed }),
		with(func(s *AgentSummary) { s.ID, s.Restore = "a2", RestoreInterrupted }),
		with(func(s *AgentSummary) { s.ID, s.Restore = "a3", RestoreAccessLowered }),
		with(func(s *AgentSummary) { s.ID, s.Restore, s.Attached = "a4", RestoreFailed, false }),
	}),
	"error_agent_resuming": NewErrorCode("p1", CodeAgentResuming, "This session is still resuming"),
	"stream_user":          NewAgentStream("a1", 1, Item{ID: "i1", Seq: 1, Ts: 10, Kind: "user", Text: "hi"}),
	"stream_user_wake":     NewAgentStream("a1", 1, Item{ID: "i1", Seq: 1, Ts: 10, Kind: "user", Text: "Delegated task t1 reached a terminal state.", Origin: "wake"}),
	"stream_user_handoff":  NewAgentStream("a1", 1, Item{ID: "i2", Seq: 2, Ts: 11, Kind: "user", Text: "Test the login form.", Origin: "handoff", From: "PM"}),
	"stream_tool_running": NewAgentStream("a1", 1, Item{ID: "i2", Seq: 2, Ts: 11, Kind: "tool", Call: &ToolCall{
		ToolUseID: "t1", Name: "Bash", Status: "running", Detail: ToolDetail{Kind: "shell", Command: "ls"},
	}}),
	"stream_tool_done": NewAgentStream("a1", 1, Item{ID: "i2", Seq: 2, Ts: 11, Kind: "tool", Call: &ToolCall{
		ToolUseID: "t2", Name: "Edit", Status: "ok", Output: ptr("done"), DurationMs: ptr(int64(5)),
		Detail: ToolDetail{Kind: "edit", Path: "a.go", Diff: &FileDiff{Lines: []DiffLine{{Number: 1, Kind: "del", Text: "a"}, {Number: 1, Kind: "add", Text: "b"}}, Additions: 1, Deletions: 1}},
	}}),
	"stream_tool_other": NewAgentStream("a1", 1, Item{ID: "i3", Seq: 3, Ts: 12, Kind: "tool", Call: &ToolCall{
		ToolUseID: "t3", Name: "mcp__x", Status: "error", Detail: ToolDetail{Kind: "other", Name: "mcp__x", Input: json.RawMessage(`{"q":1}`)},
	}}),
	"stream_tool_described": NewAgentStream("a1", 1, Item{ID: "i3", Seq: 3, Ts: 12, Kind: "tool", Call: &ToolCall{
		ToolUseID: "t3", Name: "TaskStop", Status: "running", Detail: ToolDetail{Kind: "other", Name: "TaskStop", Input: json.RawMessage(`{"task_id":"a1"}`), Description: "Standards review"},
	}}),
	"stream_subagent": NewAgentStream("a1", 1, Item{ID: "i7", Seq: 7, Ts: 16, Kind: "tool", ParentToolUseID: "t4", Call: &ToolCall{
		ToolUseID: "t5", Name: "Read", Status: "running", Detail: ToolDetail{Kind: "read", Path: "a.go"},
	}}),
	"stream_workflow_agent": NewAgentStream("a1", 1, Item{ID: "i9", Seq: 9, Ts: 18, Kind: "tool", ParentToolUseID: "t6", Call: &ToolCall{
		ToolUseID: "a7", Name: "Agent", Status: "running", Detail: ToolDetail{Kind: "task", Description: "probe-1", Model: "claude-haiku-4-5", Phase: "Probe"},
	}}),
	"stream_tasks":   NewAgentStream("a1", 1, Item{ID: "i4", Seq: 4, Ts: 13, Kind: "tasks", Tasks: []TaskItem{{Text: "x", Status: "in_progress"}}}),
	"stream_compact": NewAgentStream("a1", 1, Item{ID: "i5", Seq: 5, Ts: 14, Kind: "compact", Trigger: "manual"}),
	"stream_result":  NewAgentStream("a1", 1, Item{ID: "i6", Seq: 6, Ts: 15, Kind: "result", OK: false, Error: "interrupted"}),
	"stream_notice":  NewAgentStream("a1", 1, Item{ID: "i7", Seq: 7, Ts: 16, Kind: "notice", Text: "Stop hook: 3 tests fail"}),
	"stream_notice_switch": NewAgentStream("a1", 1, Item{ID: "i9", Seq: 9, Ts: 18, Kind: "notice", Text: "Switched from Claude Code to Codex",
		Switch: &HarnessSwitch{From: "claude", To: "codex"}}),
	"stream_notice_created": NewAgentStream("a1", 1, Item{ID: "i6", Seq: 6, Ts: 15, Kind: "notice", Text: "Bot created", Created: true}),
	"stream_notice_error":   NewAgentStream("a1", 1, Item{ID: "i8", Seq: 8, Ts: 17, Kind: "notice", Error: "API Error: 500"}),
	"timeline": NewAgentTimeline("t1", "a1", 1, []Item{
		{ID: "i1", Seq: 1, Ts: 10, Kind: "assistant", Text: "hey"},
		{ID: "i2", Seq: 2, Ts: 11, Kind: "result", OK: true, DurationMs: 5, Usage: &TurnUsage{InputTokens: 1, OutputTokens: 2}},
	}, false, 2),
	"permission_request": NewPermissionRequest(PermissionRequest{RequestID: "r1", AgentID: "a1", ToolName: "Bash", Detail: ToolDetail{Kind: "shell", Command: "rm x", Description: "remove"},
		Options: []PermissionOption{{ID: "always", Label: "Yes, and always allow access to /w"}}, Feedback: true}),
	"agent_update_delegated": NewAgentUpdate(with(func(s *AgentSummary) {
		s.ID, s.Parent, s.Relationship, s.CreatedBy = "a2", "a1", "subagent", "agent:a1"
		s.Delegation = &DelegationRef{TaskID: "task1", Status: "working", WorkState: "working"}
	})),
	"agent_delegations": NewAgentDelegations("d1", "a1", []Delegation{
		{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Write the tests", Agent: "codex", Model: "gpt-5.5", Status: "working", CreatedAt: 1},
		{TaskID: "task2", ParentID: "a1", ChildID: "a3", Title: "Review", Agent: "claude", Status: "completed", Summary: "Two findings", CreatedAt: 1, SettledAt: 2},
	}),
	"delegation_update": NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Write the tests", Agent: "codex", Status: "working", Question: "Which test runner?", CreatedAt: 1}),
	"automations_agent_made": NewAutomations([]Automation{
		{ID: "au2", Name: "Nightly tests", Prompt: "run the tests", Provider: "claude", Folder: "/Users/me/app", Schedule: Schedule{Kind: "webhook"}, Enabled: true,
			CreatedBy: "a1", Bound: "a1", Webhook: true, WebhookURL: "http://127.0.0.1:7123/hooks/au2", WebhookSecret: "s3cret"},
		{ID: "au3", Name: "Weekday check", Prompt: "check the build", Provider: "codex", Folder: "/Users/me/app", Schedule: Schedule{Kind: "days", Days: []int{1, 2, 3, 4, 5}, Time: "09:00"}, Enabled: true,
			NextRunAt: 1791450000000, CreatedBy: "a1", Webhook: true, WebhookURL: "http://127.0.0.1:7123/hooks/au3"},
	}, nil),
	"automations_bot_wake": NewAutomations([]Automation{
		{ID: "au4", Name: "Weekdays at 09:00", Prompt: "Do your job.", Provider: "claude", Folder: "/Users/me/app", Schedule: Schedule{Kind: "days", Days: []int{1, 2, 3, 4, 5}, Time: "09:00"},
			TimeZone: "Asia/Ho_Chi_Minh", Enabled: true, NextRunAt: 1791450000000, BotID: "bot-1", ResultsTo: ResultsHome, OnlyWhenFound: true, EnabledBy: "owner", EnabledAt: 1791360000000},
	}, []Run{{ID: "r9", AutomationID: "au4", Status: "succeeded", Trigger: "schedule", Summary: "Main was green, nothing to file", Quiet: true, StartedAt: 1791363600000, FinishedAt: 1791363631000}}),
	"automations_held": NewAutomations(nil, []Run{{ID: "r10", AutomationID: "au4", Status: "held", Trigger: "schedule", StartedAt: 1791363600000}}),
	"checkpoint_list": NewCheckpointList("c1", "a1", []Turn{
		{ItemSeq: 4, Top: "/w", Start: "4b825dc6", End: "9f1c2e0a", Files: 3, Added: 120, Removed: 34, Status: "captured", At: 1},
		{ItemSeq: 9, Top: "/w", Start: "9f1c2e0a", Status: "partial", At: 2},
	}),
	"checkpoint_list_empty": NewCheckpointList("c2", "a1", nil),
	"checkpoint_update":     NewCheckpointUpdate("a1", Turn{ItemSeq: 9, Top: "/w", Start: "9f1c2e0a", End: "1a2b3c4d", Files: 1, Added: 2, Status: "captured", At: 2}),
	"checkpoint_preview": CheckpointPreview{Type: "checkpoint.preview", ID: "c3", AgentID: "a1", ItemSeq: 9, Paths: []string{"a.go", "b.go"},
		Edited: []string{"a.go"}, Others: []string{}, Skipped: []string{"build/out.bin"}, Commits: 2, Files: true},
	"checkpoint_preview_branch": CheckpointPreview{Type: "checkpoint.preview", ID: "c4", AgentID: "a1", ItemSeq: 9, Paths: []string{}, Edited: []string{},
		Others: []string{}, Skipped: []string{}, Reason: "The branch changed from main to fix since this message"},
	"checkpoint_rewind": NewCheckpointRewound("c5", "a1", "Now add tests", []string{"a.go"}, []string{"b.go"}),
	"queue_list": NewQueueList("q1", "a1", []QueueEntry{
		{ID: "e1", Text: "also fix the lint", Origin: "user", State: "pending", Order: 1},
		{ID: "e2", Text: "Write the tests finished.", Origin: "wake", State: "pending", Order: 2},
		{ID: "e3", Text: "Test the login form.", Origin: "handoff", State: "pending", Order: 3},
	}),
	"queue_update": NewQueueUpdate("a1", nil),
	"stream_delivery": NewAgentStream("a1", 1, Item{ID: "i9", Seq: 9, Ts: 18, Kind: "delivery", Delivery: &Delivery{
		TaskIDs: []string{"task1"}, ChildIDs: []string{"a2"}, Titles: []string{"Write the tests"}, Agents: []string{"codex"}, Outcome: "done"}}),
	"stream_delivery_pr": NewAgentStream("a1", 1, Item{ID: "i10", Seq: 10, Ts: 19, Kind: "delivery", Delivery: &Delivery{
		TaskIDs: []string{"task1"}, ChildIDs: []string{"a2"}, Titles: []string{"Write the tests"}, Agents: []string{"claude"}, Outcome: "done",
		PRs: []DeliveryPR{{TaskID: "task1", PRRef: PRRef{Repo: "acme/site", Number: 7}}}}}),
	"stream_connector_request": NewAgentStream("a1", 1, Item{ID: "i11", Seq: 11, Ts: 20, Kind: "connector_request", ConnectorRequest: &ConnectorRequest{Name: "jira", Reason: "Read the sprint's tickets."}}),
	"delegation_update_pr":     NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Write the tests", Agent: "claude", Status: "completed", CreatedAt: 1, SettledAt: 2, PR: PRRef{Repo: "acme/site", Number: 7}}),
	"stream_file":              NewAgentStream("a1", 1, Item{ID: "i12", Seq: 12, Ts: 21, Kind: "file", File: &SentFile{BotID: "bot-1", FileID: "F4K2", Name: "report.pdf", Size: 5}}),
	"bot_attachment":           BotAttachment{Type: "bot.attachment", ID: "ba", BotID: "bot-1", FileID: "F4K2", Name: "report.pdf", Data: []byte("%PDF-")},
	"permission_resolved":      NewPermissionResolved("r1", "allow"),
	"ack":                      NewAck("p1"),
	"agent_delivery":           NewAgentDelivery("prompt-k3x9-1", "a1", DeliveryStarted, ""),
	"agent_delivery_failed":    NewAgentDelivery("prompt-k3x9-2", "a1", DeliveryFailed, "This session is still resuming"),
	"error":                    NewError("p1", "Unknown agent: zz"),
	"agent_creating":           NewAgentCreating("c1", "r1", "t1", "/w/fix", true),
	"agent_created":            NewAgentCreated("c1", "r1", "a1", "t1"),
	"agent_progress":           NewAgentProgress("c1", "r1", StepFetch, "Couldn't fetch, using local main"),
	"agent_providers":          NewAgentProviders("p1", providerInfos(), "full", "ask", "edits"),
	"error_detail":             NewCodedError("create-r1", "spawn_failed", "Setup exited 1", "npm ERR! missing script: setup"),
	"hello_ok_host":            helloOKHost(),
	"host_changed":             NewHostChanged(HostState{Tailnet: true, KeepingAwake: true, Terminals: true}),
	"error_coded":              NewErrorCode("h1", "client_too_old", "Update Pocket on this phone"),
	"pair_ok":                  NewPairOK("p1", "3fa9c1d2e5f60718293a4b5c6d7e8f90", "dG9rZW4tdG9rZW4tdG9rZW4tdG9rZW4tdG9rZW4tdG9"),
	"hello_ok_scopes": func() HelloOK {
		h := NewHelloOK("h1", "mac", 3, []string{"pair.v1", "scopes.v1"})
		h.Scopes = []string{"observe", "drive", "approve", "spawn", "owner"}
		return h
	}(),
	"hello_ok_version": func() HelloOK {
		h := NewHelloOK("h1", "mac", 3, []string{"pair.v1"})
		h.Version = "0.1.0"
		return h
	}(),
	"hello_ok_lan": func() HelloOK {
		h := NewHelloOK("h1", "mac", 3, []string{"pair.v1"})
		h.LAN, h.Pin = []string{"192.168.1.20:4517"}, "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE"
		return h
	}(),
	"pair_offer":         NewPairOffer("b1", "anywhere://pair?v=1&h=100.64.0.1:4517&c=abcdefghijklmnopqrstuv", "abcdefghijklmnopqrstuv", 1790000000000),
	"pair_done":          NewPairDone("d1", "iPhone"),
	"error_scope_denied": NewErrorCode("r1", CodeScopeDenied, "permission.resolve needs approve; run it outside Pocket Terminals, or against a scratch pocketd (POCKETD_SOCK)"),
	"project_list": NewProjectList("p1", []Project{{ID: "p1a2b3c4d5e6f7a8", Path: "/Users/me/dev/pocket", Name: "pocket", Worktrees: []Worktree{
		{Name: "pocket", Path: "/Users/me/dev/pocket", Branch: "main", IsMain: true},
		{Name: "calm-otter", Path: "/Users/me/.worktrees/pocket/calm-otter", Branch: ""},
	}}}),
	"worktree_names":   NewWorktreeNames(map[string]string{"/Users/me/wt/calm-otter": "Fix login"}),
	"naming_failed":    NewNamingFailed("a1"),
	"local_list":       NewLocalList([]Local{{ID: "l1", Project: "/Users/me/dev/pocket", Name: "Local 2"}}),
	"local_list_empty": NewLocalList(nil),
	"bot_list": NewBotList([]BotInfo{
		{ID: "bot-1", Name: "Tech Lead", Project: "/Users/me/dev/pocket", Template: "tpl_abcdefghijklmnop", Model: "opus", Effort: "high",
			Access: "full", GitHubIdentity: "app", Paused: true, TerminalID: "t1", CreatedAt: 1, Connectors: []string{"linear", "search-console"},
			CodeWork: "queued", OpenAtOnce: 3, TicketQuiet: []string{"closed"}, TicketOnlyFound: true, Tickets: true, Reviews: true,
			BotWakes: []BotWake{{From: "bot-2", About: "a test that fails after a bump", AnswerWithinHours: 24, Enabled: true}}},
		{ID: "bot-2", Name: "Scout", Access: "ask", CreatedAt: 2, Unread: true, UnreadAgentID: "a1", UnreadItemID: "i4"},
	}),
	"bot_list_empty": NewBotList(nil),
	"bot_list_design": NewBotList([]BotInfo{
		{ID: "bot-6", Name: "Scout", Project: "/Users/me/dev/zoes", Projects: []string{"/Users/me/dev/zoes", "/Users/me/dev/site", "/Users/me/dev/docs"},
			Access: "ask", Avatar: "mascot:cap:mint", CreatedAt: 6, Pinned: true, PinnedAt: 7, Job: "Finds pages that fell in search and says why.",
			NewWork: "now", Folders: []string{"apps/web/**"}, Allow: []string{"pnpm vitest run apps/web", "git status*"}},
	}),
	"bot_marks": NewBotMarks("bot-1", []botstore.Mark{
		{AgentID: "a1", ItemID: "i3", Kind: botstore.MarkReact, Value: "👍", At: 1},
		{AgentID: "a2", ItemID: "i1", Kind: botstore.MarkPin, At: 2},
		{AgentID: "a1", ItemID: "i3", Kind: botstore.MarkReact, Value: "🎉", At: 3},
	}),
	"bot_marks_empty": NewBotMarks("bot-2", nil),
	"bot_timeline_reply": NewBotTimeline("tl", "bot-1", []BotChat{
		{AgentID: "a2", StartedAt: 5, Items: []Item{{ID: "i2", Seq: 2, Ts: 6, Kind: "user", Text: "Why that one?",
			ReplyTo: &ReplyTo{AgentID: "a1", ItemID: "i4", Snippet: "I'd drop the old sitemap"}}}},
	}, false),
	"bot_timeline_files": NewBotTimeline("tl", "bot-1", []BotChat{
		{AgentID: "a2", StartedAt: 5, Items: []Item{
			{ID: "i3", Seq: 3, Ts: 7, Kind: "user", Text: "Is this the page?", Files: []ItemFile{
				{FileID: "f4k2", Name: "chart.png", Kind: FileImage, Width: 640, Height: 400}, {FileID: "f4k3", Name: "export.csv", Kind: FileOther}}},
			{ID: "i4", Seq: 4, Ts: 9, Kind: "result", DurationMs: 2, Stopped: &Stopped{By: StoppedByOwner}},
		}},
	}, false),
	"bot_library": NewBotLibrary("lb", "bot-1", []LibraryEntry{
		{ID: 9, Kind: "pin", Title: "I'd drop the old sitemap", At: 9, AgentID: "a1", ItemID: "i4"},
		{ID: 8, Kind: "link", Title: "example.com/rankings", URL: "https://example.com/rankings", At: 8, AgentID: "a1", ItemID: "i3"},
		{ID: 7, Kind: "image", Title: "chart.png", FileID: "f4k2", At: 7, AgentID: "a1", ItemID: "i2"},
	}, true),
	"bot_library_empty":   NewBotLibrary("lb", "bot-1", nil, false),
	"bot_attachment_done": NewBotAttachmentDone("ap", "bot-1", "f4k2"),
	"bots_stopped":        NewBotsStopped("st", 1, 2, 3),
	"bot_notice":          NewBotNotice("bot-1", "Saved to Scout's settings"),
	"bot_proof": NewBotProof("pf", "bot-1", "task1", BotProof{Tree: "/w/fix",
		PR:     &ProofPR{PRRef: PRRef{Repo: "acme/site", Number: 809}, Title: "Retry uploads", URL: "https://github.com/acme/site/pull/809", Base: "main", Head: "fix/retry"},
		Checks: &Checks{Passed: 11, Failed: 1}, Mergeable: "MERGEABLE", Behind: 2, Diff: &WorkDiff{Additions: 48, Deletions: 12, Files: 3},
		Flags: []ProofFlag{{Kind: FlagSkippedTest, Text: "retries twice"}, {Kind: FlagOutsideFolders, Paths: []string{"README.md"}}}}),
	"bot_proof_problem": NewBotProof("pf", "bot-1", "task1", BotProof{Problem: "noPR"}),
	"bot_tasks_list": NewBotTasks("tl", "bot-1", TaskCounts{Needs: 2, Working: 1, Todo: 1, Done: 4, Failed: 1, Stopped: 1}, []TaskRow{
		{TaskID: "task2", Title: "Fix the flaky upload test", Group: TaskNeeds, CreatedAt: 20, Preview: "Run make deploy?", Agent: "claude", Branch: "fix-uploads"},
		{TaskID: "task1", Title: "Retry uploads", Group: TaskNeeds, CreatedAt: 10, Preview: "Start a worker on this?", Agent: "codex"},
	}, "c2"),
	"bot_tasks_list_count": NewBotTasks("tc", "bot-1", TaskCounts{Needs: 1}, nil, ""),
	"bot_task_detail": NewBotTaskDetail("td", "bot-1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Retry uploads", Agent: "claude", Status: "working", CreatedAt: 1,
		Steps: []WorkStep{{Text: "Add the retry", State: "cur"}}, Earlier: 1, Total: 2, Branch: "retry-uploads", Ask: &WorkAsk{RequestID: "r1", AgentID: "a2", Command: "make test"}},
		"Make uploads retry on a 5xx.", []WorkStep{{Text: "Read the uploader", State: "done"}, {Text: "Add the retry", State: "cur"}}, 3),
	"bot_task_activity": NewBotTaskActivity("ta", "bot-1", "task1", []TaskEvent{
		{ID: "ask:r1", Time: 40, Kind: EventPermission, Title: "Wants to run make test", RequestID: "r1"},
		{ID: "comment:cm-1", Time: 30, Kind: EventComment, Title: "You commented", Text: "Keep the old endpoint working too."},
		{ID: "tool:t3", Time: 20, Kind: EventTool, Title: "Edit upload.go", File: "src/upload.go", Result: "done"},
		{ID: "task:task1:created", Time: 10, Kind: EventCreated, Title: "Created", Text: "Make uploads retry on a 5xx."},
	}, "c3"),
	"bot_task_comments": NewBotTaskComments("tm", "bot-1", "task1", []TaskComment{
		{ID: "cm-2", AuthorKind: AuthorBot, AuthorID: "bot-1", Text: "Done: the old endpoint stays.", CreatedAt: 31},
		{ID: "cm-1", AuthorKind: AuthorOwner, AuthorID: "owner", Text: "Keep the old endpoint working too.", CreatedAt: 30},
	}, ""),
	"bot_task_comment":      NewBotTaskComment("tp", "bot-1", "task1", TaskComment{ID: "cm-1", AuthorKind: AuthorOwner, AuthorID: "owner", Text: "Keep the old endpoint working too.", CreatedAt: 30}),
	"bot_tasks_changed":     NewBotTasksChanged("bot-1", "task1", []string{SectionList, SectionComments}),
	"bot_tasks_changed_all": NewBotTasksChanged("bot-1", "", nil),
	"delegation_update_steps": NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Retry uploads", Agent: "claude", Status: "working", CreatedAt: 1,
		Steps:   []WorkStep{{Text: "Read the uploader", State: "done"}, {Text: "Add the retry", State: "cur"}, {Text: "Run the tests", State: "todo"}},
		Earlier: 2, Total: 6, Branch: "fix/retry", Ask: &WorkAsk{RequestID: "r1", AgentID: "a2", Command: "pnpm vitest run apps/web"}}),
	"delegation_update_diff": NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Retry uploads", Agent: "claude", Status: "failed", CreatedAt: 1, SettledAt: 2,
		Steps: []WorkStep{{Text: "Run the tests", State: "fail"}}, Total: 1, Branch: "fix/retry", Diff: &WorkDiff{Additions: 48, Deletions: 12, Files: 3}}),
	"delegation_update_goal": NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", ChildID: "a2", Title: "Fix sign-in", Agent: "claude", Status: "completed", CreatedAt: 1,
		Goal: &BotGoal{ID: "goal_1", Text: "Fix sign-in and prove it stays fixed", Owner: "bot-1", State: "open", Blocker: "QA's run", NeedsYou: "Keep the old cookie?", Next: "Recheck after the retry", Retries: 1, Attempts: 1,
			Criteria: []BotGoalCriterion{{Text: "A second click submits once", Verify: true, Status: "passed", Previous: "failed", How: "go test -run TestDouble", Evidence: "ok", Revision: "abc123"},
				{Text: "Works in Safari", Status: "unverified", Stale: true, Claim: true, Reason: "no browser", Next: "run on a Mac"}}}}),
	"delegation_update_queued": NewDelegationUpdate("a1", Delegation{TaskID: "task1", ParentID: "a1", Title: "Retry uploads", Agent: "claude", Status: "queued", CreatedAt: 1, QueuedFor: QueuedForStart}),
	"bot_timeline_work": NewBotTimeline("tl", "bot-1", []BotChat{
		{AgentID: "a2", StartedAt: 5, Items: []Item{
			{ID: "i1", Seq: 1, Ts: 6, Kind: "ask", Ask: &Ask{RequestID: "r1", ToolName: "Bash", Detail: ToolDetail{Kind: "shell", Command: "make deploy"}, Of: &AskPlace{N: 1, Total: 2}}},
			{ID: "i2", Seq: 2, Ts: 7, Kind: "ask", Ask: &Ask{RequestID: "r0", ToolName: "Bash", Detail: ToolDetail{Kind: "shell", Command: "git status"}, Answer: AnswerAlways}},
			{ID: "i3", Seq: 3, Ts: 8, Kind: "handoff", Handoff: &Handoff{TaskID: "task2", To: "bot-2", Brief: "Review PR 809", State: "done", StartedAt: 8}},
			{ID: "i4", Seq: 4, Ts: 9, Kind: "report", Text: "Looks good.", Via: &Via{Kind: ViaReport, From: "bot-2", TaskID: "task2"}},
			{ID: "i5", Seq: 5, Ts: 10, Kind: "user", Text: "Check the sitemap", Origin: "handoff", From: "Reviewer", Via: &Via{Kind: ViaHandoff, From: "bot-2", TaskID: "task3", Brief: "Check the sitemap"}},
		}},
	}, false),
	"bot_list_work": NewBotList([]BotInfo{{ID: "bot-1", Name: "Scout", Access: "ask", CreatedAt: 1, Running: 3, Needs: "Wants to run make deploy"}}),
	"bot_list_harness": NewBotList([]BotInfo{
		{ID: "bot-4", Name: "Reviewer", Agent: "codex", Model: "gpt-5.5", Workers: []string{"codex", "claude"}, Access: "ask", CreatedAt: 4},
	}),
	"bot_list_host": NewBotList([]BotInfo{
		{ID: "bot-5", Name: "Builder", Access: "auto", CreatedAt: 5, Host: "devbox", HomeAgentID: "devbox/a9"},
		{ID: "bot-6", Name: "Nightly", Access: "auto", CreatedAt: 6, Host: "devbox", HostError: "Couldn't reach devbox"},
	}),
	"group_list": NewGroupList([]GroupInfo{
		{ID: "team-a1b2c3", Name: "Crew", Project: "/Users/me/dev/pocket", Template: "tpl_abcdefghijklmnop",
			Members: []string{"bot-1", "bot-2"}, CreatedAt: 1},
		{ID: "group-2", Name: "Scouts", GitHubIdentity: "owner", CreatedAt: 2},
	}),
	"bot_list_first_run": NewBotList([]BotInfo{{ID: "bot-3", Name: "SEO watcher", Access: "ask", Avatar: "🔎", FirstRun: true, Kickoff: KickoffRunning, TerminalID: "t-3", CreatedAt: 3}}),
	"bot_list_kickoff_failed": NewBotList([]BotInfo{{ID: "bot-3", Name: "SEO watcher", Access: "ask", FirstRun: true, Kickoff: KickoffNoReply,
		KickoffError: "Invalid API key · Please run /login", TerminalID: "t-3", CreatedAt: 3}}),
	"bot_file":         NewBotFile("r1", "bot-1", "SOUL.md", "I watch rankings.\n", "a1b2c3"),
	"bot_file_new":     NewBotFile("r2", "bot-1", "skills/seo/SKILL.md", "", ""),
	"bot_skills":       NewBotSkills("bot-1", []SkillInfo{{Name: "weekly-report", Sha: "a1b2", Approved: true}, {Name: "crawl", Sha: "c3d4"}}),
	"bot_skills_empty": NewBotSkills("bot-2", nil),
	"bot_memory": NewBotMemory("m1", "bot-1", []MemoryFact{
		{ID: "mem-2", Text: "login.spec.ts is flaky: about 1 run in 6 on main", State: "new", Source: MemorySource{Kind: "run", Label: "run Dec 1 9:00"}, CreatedAt: 3, ChangedAt: 3},
		{ID: "mem-1", Text: "Never merge without asking", State: "kept", Source: MemorySource{Kind: "chat", Label: "home chat"}, CreatedAt: 1, ChangedAt: 2},
		{ID: "mem-0", Text: "Keep the sidebar on the left", State: "kept", Source: MemorySource{Kind: "chat", Label: "home chat"}, CreatedAt: 1, ChangedAt: 1, Project: "p1"},
	}, []MemoryEntry{
		{ID: "mch-3", FactID: "mem-2", Change: "added", Actor: "bot", Text: "login.spec.ts is flaky: about 1 run in 6 on main", At: 3, Undoable: true},
		{ID: "mch-2", FactID: "mem-1", Change: "kept", Actor: "owner", Text: "Never merge without asking", At: 2, Undoable: true},
		{ID: "mch-1", FactID: "mem-1", Change: "added", Actor: "bot", Text: "Never merge without asking", At: 1},
	}),
	"bot_memory_empty": NewBotMemory("", "bot-2", nil, nil),
	"bot_memory_tidied": NewBotMemory("", "bot-1", []MemoryFact{
		{ID: "mem-4", Text: "Never merge, even when CI is green; ask first", State: "kept", Source: MemorySource{Kind: "chat", Label: "home chat"}, CreatedAt: 1, ChangedAt: 9},
		{ID: "mem-3", Text: "CI uses Node 18", State: "archived", Source: MemorySource{Kind: "run", Label: "run Nov 27 9:00"}, CreatedAt: 3, ChangedAt: 9},
	}, []MemoryEntry{
		{ID: "tdy-1", Change: "tidied", Actor: "tidy", Text: "Tidied 2 lines: 1 merged, 1 moved to archive", At: 9, Undoable: true,
			Merged:   []MemoryMerge{{From: []string{"Never merge without asking", "Don't merge even when CI is green"}, Into: "Never merge, even when CI is green; ask first"}},
			Archived: []string{"CI uses Node 18"}},
		{ID: "mch-1", FactID: "mem-3", Change: "added", Actor: "bot", Text: "CI uses Node 18", At: 3},
	}),
	"bot_activity": NewBotActivity("a1", "bot-1", []ActivityEntry{
		{ID: "memory:mch-3", Kind: ActivityMemory, At: 6, Title: "Remembered “login.spec.ts is flaky”", State: "added", Detail: "run Dec 1 9:00", Undo: "mch-3"},
		{ID: "run:run-2", Kind: ActivityRun, At: 5, Title: "Woke because #42 merged: main is green again", State: "done", Trigger: TriggerTicket, AgentID: "a1", EndedAt: 5},
		{ID: "ticket:t-42", Kind: ActivityTicket, At: 4, Title: "Fix flaky login test", State: "live", Status: "idle", TicketID: "t-42", Number: 42},
		{ID: "handoff:task-1", Kind: ActivityHandoff, At: 3, Title: "Asked Dep Review: did Renovate PR #417 touch login", State: "answered", Detail: "only devDependencies changed"},
		{ID: "run:run-1", Kind: ActivityRun, At: 2, Title: "Woke on schedule: gh isn't signed in", State: "failed", Trigger: TriggerSchedule, AutomationID: "auto-1", EndedAt: 2},
		{ID: "ticket:t-38", Kind: ActivityTicket, At: 1, Title: "Retry flaky websocket test", State: "closed", ClosedWhy: "closed", TicketID: "t-38", Number: 38},
	}, nil),
	"bot_activity_empty": NewBotActivity("", "bot-2", nil, nil),
	"bot_activity_work": NewBotActivity("a2", "bot-1", []ActivityEntry{
		{ID: "worker:task-3", Kind: ActivityWorker, At: 9, Title: "Fix the login", State: "completed", Detail: "Opened the pull request", AgentID: "a2", EndedAt: 9, Bucket: BucketDone, PR: PRRef{Repo: "acme/site", Number: 7},
			Recalled: []Recalled{{ID: "mem-0", Text: "Keep the sidebar on the left", Project: "p1", Source: MemorySource{Kind: "chat", Label: "home chat"}}}},
		{ID: "worker:task-4", Kind: ActivityWorker, At: 8, Title: "Bump the SDK", State: "queued", Bucket: BucketNext},
		{ID: "handoff:task-2", Kind: ActivityHandoff, At: 7, Title: "Asked QA: check the login", State: "sent", Bucket: BucketNow},
	}, nil),
	"bot_activity_suggestions": NewBotActivity("a3", "bot-1", []ActivityEntry{
		{ID: "worker:task-5", Kind: ActivityWorker, At: 9, Title: "Fix the login", State: "failed", Detail: "go test ./... exited 1", AgentID: "a5", EndedAt: 9, Bucket: BucketDone},
	}, []Suggestion{
		{ID: "worker:task-5", At: 9, Title: "Worker failed: Fix the login", Why: "go test ./... exited 1", AgentID: "a5", TaskID: "task-5"},
		{ID: "ticket:t-7/a7", At: 4, Title: "Ticket failed: Bump the SDK", AgentID: "a7", TicketID: "t-7"},
	}),
	"bot_timeline": NewBotTimeline("tl", "bot-1", []BotChat{
		{AgentID: "a1", StartedAt: 1, Items: []Item{{ID: "i1", Seq: 1, Ts: 1, Kind: "user", Text: "hi"}}},
		{AgentID: "a2", StartedAt: 5, Items: []Item{{ID: "i1", Seq: 1, Ts: 5, Kind: "assistant", Text: "hello"}}},
	}, true),
	"bot_timeline_empty": NewBotTimeline("tl", "bot-2", nil, false),
	"draft_list": NewDraftList([]DraftInfo{
		{ID: "drf-1", Kind: DraftSkill, ProposerBotID: "bot-1", Status: DraftOpen, Why: "You asked for this twice",
			DraftBody: DraftBody{Skill: &SkillDraft{Name: "weekly-report", Body: "Every Monday, list the pages that fell."}}, CreatedAt: 1, ExpiresAt: 1209600001},
		{ID: "drf-2", Kind: DraftBot, ProposerBotID: "bot-1", Status: DraftExpired,
			DraftBody: DraftBody{Bot: &BotDraft{Name: "Scout", Soul: "Finds pages.", Skills: []SkillDraft{{Name: "crawl", Body: "Crawl the sitemap."}}, Connectors: []string{"linear"}}},
			CreatedAt: 1, ExpiresAt: 2},
		{ID: "drf-3", Kind: DraftBot, ProposerBotID: "bot-1", Status: DraftAccepted,
			DraftBody: DraftBody{Bot: &BotDraft{Name: "Scout"}},
			Result:    &DraftResult{BotIDs: []string{"bot-3"}}, CreatedAt: 1, ExpiresAt: 2},
		{ID: "drf-4", Kind: DraftMemory, ProposerBotID: "bot-1", Status: DraftOpen, Why: "no, always indent with two spaces",
			DraftBody: DraftBody{Memory: &MemoryDraft{Text: "Indent with two spaces", Project: "p1", Replaces: "mem-1", Previous: "Indent with tabs", Quote: "no, always indent with two spaces"}},
			CreatedAt: 1, ExpiresAt: 1209600001},
	}),
	"draft_list_empty": NewDraftList(nil),
	"template_list": NewTemplateList("r1", []TemplateInfo{
		{ID: "tpl_abcdefghijklmnop", Name: "Crew", Source: TemplateUser, Description: "Plans, builds and ships a product with you.",
			GitHubIdentity: IdentityApp, Members: []TemplateMemberInfo{{Key: "pm", Name: "PM", Model: "opus", Skills: []string{"triage"}}, {Key: "dev", Name: "Developer"}},
			Connectors: []string{"jira"}, Automations: 1},
		{ID: "tpl-1", Name: "SEO desk", Source: TemplateUser, GitHubIdentity: IdentityOwner},
	}),
	"template_list_push": NewTemplateList("", nil),
	"permission_request_from": NewPermissionRequest(PermissionRequest{RequestID: "r2", AgentID: "a1", ToolName: "Bash",
		Detail: ToolDetail{Kind: "shell", Command: "rm x", Description: "remove"}, Feedback: true, FromAgentID: "a2", FromBot: "Tech Lead"}),
	"agent_update_bot": NewAgentUpdate(with(func(s *AgentSummary) { s.Bot = &Bot{Role: "pm", Name: "PM", ID: "bot-1"} })),
	"agent_update_placed": NewAgentUpdate(with(func(s *AgentSummary) {
		s.ProjectID, s.Tree = "p1a2b3c4d5e6f7a8", "/Users/me/.anywhere/worktrees/pocket/calm-otter"
	})),
	"registry_list_empty": NewRegistryList(nil, nil, SharedSettings{}),
	"registry_list": NewRegistryList([]RegistryProject{
		{ID: "p1a2b3c4d5e6f7a8", Path: "/Users/me/app", Origin: "git@github.com:me/app.git", Repo: RepoConfig{
			Name: "App", Color: 4286578816, Setup: "make setup", Teardown: "make clean", DevURL: "http://localhost:3000",
			Launch:    json.RawMessage(`{"provider":"claude","model":"opus","effort":"","access":"full","account":""}`),
			Icon:      json.RawMessage(`{"emoji":"A"}`),
			GhAccount: "work", Accounts: map[string]string{"claude": "3f9a0c1b2d4e"}, Hidden: []string{"codex"}}},
		{ID: "q9b8c7d6e5f4a3b2", Path: "/Users/me/other"},
	}, []string{"/Users/me/.anywhere/worktrees/app/cute-boa"},
		SharedSettings{Git: GitSettings{Remote: "fork", CommitAll: ptr(false), ForceWithLease: true}, Access: "edits", WorktreeRoot: "/Users/me/.anywhere/worktrees"}),
}

func helloOKHost() HelloOK {
	ok := NewHelloOK("h1", "mac", 3, []string{CapHost})
	ok.Host = &HostState{Tailnet: true, Terminals: true}
	ok.HostID = "9f86d081884c7d659a2feaa0c55ad015"
	return ok
}

func all(goldens ...map[string]any) map[string]any {
	out := map[string]any{}
	for _, g := range goldens {
		maps.Copy(out, g)
	}
	return out
}

// TestServerGolden pins the exact JSON the phone decodes.
func TestServerGolden(t *testing.T) {
	for name, msg := range all(serverGolden, phoneServerGolden, hostsServerGolden, cloudServerGolden, portsServerGolden, simServerGolden, boatServerGolden) {
		got, err := json.MarshalIndent(msg, "", "  ")
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		path := filepath.Join("testdata", "golden", "server", name+".json")
		if *update {
			if err := os.WriteFile(path, append(got, '\n'), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("%s: %v (run with -update)", name, err)
		}
		if !bytes.Equal(bytes.TrimSpace(want), got) {
			t.Errorf("%s:\n got %s\nwant %s", name, got, want)
		}
	}
}

// TestClientGolden proves every message the phone may send decodes here.
func TestClientGolden(t *testing.T) {
	files, _ := filepath.Glob(filepath.Join("testdata", "golden", "client", "*.json"))
	if len(files) == 0 {
		t.Fatal("no client golden files")
	}
	for _, f := range files {
		raw, _ := os.ReadFile(f)
		if _, err := DecodeClient(raw); err != nil {
			t.Errorf("%s: %v", filepath.Base(f), err)
		}
	}
}

func TestDecodeClientRejects(t *testing.T) {
	for _, raw := range []string{
		`{"type":"checkpoint.list","id":"1"}`,
		`{"type":"checkpoint.preview","id":"1","agentId":"a"}`,
		`{"type":"checkpoint.preview","id":"1","agentId":"a","itemSeq":0}`,
		`{"type":"checkpoint.preview","id":"1","agentId":"a","itemSeq":"4"}`,
		`{"type":"checkpoint.rewind","id":"1","agentId":"a","itemSeq":4.5}`,
		`{"type":"checkpoint.rewind","id":"1","agentId":"","itemSeq":4}`,
		`{"type":"checkpoint.rewind","id":"1","agentId":"a","itemSeq":4,"files":"yes"}`,
		`{"type":"project.add","id":"1"}`,
		`{"type":"project.add","id":"1","path":""}`,
		`{"type":"project.add","id":"1","path":"/p","repo":null}`,
		`{"type":"project.add","id":"1","path":"/p","repo":{"color":"red"}}`,
		`{"type":"project.remove","id":"1"}`,
		`{"type":"project.set","id":"1","path":"/p"}`,
		`{"type":"project.set","id":"1","repo":{}}`,
		`{"type":"worktree.track","id":"1","path":"/p"}`,
		`{"type":"worktree.track","id":"1","tracked":true}`,
		`{"type":"settings.shared","id":"1"}`,
		`{"type":"settings.shared","id":"1","settings":{"git":"fork"}}`,
		`{"type":"agent.providers","id":"1","fresh":"yes"}`,
		`not json`,
		`{"type":"agent.list"}`,
		`{"type":"agent.create","id":"1","cwd":"/","profileId":"p","prompt":"x"}`,
		`{"type":"agent.prompt","id":"1","agentId":"a"}`,
		`{"type":"agent.timeline","id":"1","agentId":"a","limit":501}`,
		`{"type":"agent.view","id":"1","agentIds":[],"front":"yes"}`,
		`{"type":"permission.resolve","id":"1","requestId":"r","decision":"maybe"}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c"}`,
		`{"type":"agent.timeline","id":"1","agentId":"a","limit":0}`,
		`{"type":"agent.timeline","id":"1","agentId":"a","limit":-5}`,
		`{"type":"agent.timeline","id":"1","agentId":"a","limit":null}`,
		`{"type":"agent.prompt","id":"1","agentId":"a","text":null}`,
		`{"type":"agent.close","id":null,"agentId":"a"}`,
		`{"type":"agent.view","id":"1"}`,
		`{"type":"agent.pin","id":"1","agentId":"a"}`,
		`{"type":"skills.list","id":"1","provider":"claude"}`,
		`{"type":"skills.list","id":"1","provider":"claude","project":""}`,
		`{"type":"agent.settings","id":"1","agentId":"a"}`,
		`{"type":"agent.mcp","id":"1","agentId":"a","action":"auth"}`,
		`{"type":"agent.mcp","id":"1","agentId":"a","action":"delete","server":"x"}`,
		`{"type":"agent.mcp","id":"1","agentId":"a","server":"x"}`,
		`{"type":"agent.settings","id":"1","agentId":"a","access":"settings"}`,
		`{"type":"agent.settings","id":"1","agentId":"a","access":"root"}`,
		`{"type":"agent.settings","id":"1","agentId":"a","options":{}}`,
		`{"type":"agent.settings","id":"1","agentId":"a","options":{"fast":true}}`,
		`{"type":"agent.pin","id":"1","agentId":"a","pinned":"yes"}`,
		`{"type":"agent.view","id":"1","agentIds":null}`,
		`{"type":"agent.seen","id":"1","agentIds":"a1"}`,
		`{"type":"agent.seen","id":"1","agentIds":[1]}`,
		`{"type":"agent.seen","id":"1","agentIds":["a1",null]}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"caps":"pair.v1"}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"caps":[1]}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"protocol":{"min":3}}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"protocol":{"min":3,"max":3.5}}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"protocol":null}`,
		`{"type":"pair","id":"1","name":"iPhone","platform":"ios"}`,
		`{"type":"pair","id":"1","code":"c","name":"iPhone","platform":"windows"}`,
		`{"type":"pair","id":"1","code":"c","platform":"ios"}`,
		`{"type":"project.list"}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w","new":{"name":"n"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask","plan":false,"argv":["sh"]}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask"}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"gemini","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask","plan":false,"prompt":"` + strings.Repeat("x", MaxPrompt+1) + `"}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask","plan":false,"ACCESS":"full"}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"Worktree":"/w"},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n","Base":"main"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"branch":"b","base":"main"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"pr":"7","base":"main"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"pr":"7","branch":"b"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n","Branch":"b"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w","new":null},"provider":"claude","access":"ask","plan":false,"model":null}}`,
		`{"type":"config.set","id":"1","key":"phone.maxAccess","value":"settings"}`,
		`{"type":"config.set","id":"1","key":"theme","value":"ask"}`,
		`{"type":"worktree.rename","id":"1","path":"","title":"x"}`,
		`{"type":"worktree.rename","id":"1","path":"/p"}`,
		`{"type":"worktree.rename","id":"1","path":"/p","title":null}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n","branch":"b","autoName":true}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"pr":"1","autoName":true}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"local":"l1","autoName":true},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n"},"autoName":true},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"local.create","id":"1","localId":"/x","project":"/p","name":"n"}`,
		`{"type":"local.create","id":"1","localId":"","project":"/p","name":"n"}`,
		`{"type":"local.create","id":"1","localId":"a b","project":"/p","name":"n"}`,
		`{"type":"local.create","id":"1","localId":"` + strings.Repeat("a", 65) + `","project":"/p","name":"n"}`,
		`{"type":"local.create","id":"1","localId":"l1","project":"/p"}`,
		`{"type":"local.create","id":"1","localId":"l1","project":"","name":"n"}`,
		`{"type":"local.create","id":"1","localId":"l1","name":"n"}`,
		`{"type":"local.rename","id":"1","localId":"l1","title":null}`,
		`{"type":"agent.rename","id":"1","agentId":"a1","title":""}`,
		`{"type":"agent.rename","id":"1","title":"x"}`,
		`{"type":"agent.rename","id":"1","agentId":"a1"}`,
		`{"type":"local.rename","id":"1","title":"x"}`,
		`{"type":"local.delete","id":"1"}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w","local":"l1"},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"local":"/x"},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"local":""},"provider":"claude","access":"ask","plan":false}}`,
		`null`,
	} {
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: got %v, want ErrMalformed", raw, err)
		}
	}
}

func TestDecodeClientAcceptsWhatTheSchemaAccepts(t *testing.T) {
	for _, raw := range []string{
		`{"type":"agent.list","id":""}`,
		`{"type":"agent.close","id":"1","agentId":""}`,
		`{"type":"agent.list","id":"1","agentId":5}`,
		`{"type":"agent.timeline","id":"1","agentId":"a","sinceSeq":1.5,"limit":2.5}`,
		`{"type":"hello","id":"1","token":"","clientId":"","protocolVersion":2.0}`,
		`{"type":"agent.view","id":"1","agentIds":[]}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"full","plan":true,"prompt":"` + strings.Repeat("x", MaxPrompt) + `"}}`,
		`{"type":"hello","id":"1","token":"t","clientId":"c","protocolVersion":3,"caps":[],"protocol":{"min":3,"max":3.0}}`,
		`{"type":"pair","id":"1","code":"c","name":"","platform":"android"}`,
		`{"type":"hello","id":"1","clientId":"desktop","protocolVersion":3}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"branch":"b"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n","branch":"b"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"pr":"#7"}},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"worktree.rename","id":"1","path":"/p","title":""}`,
		`{"type":"local.rename","id":"1","localId":"l1","title":""}`,
		`{"type":"local.create","id":"1","localId":"` + strings.Repeat("a", 64) + `","project":"/p","name":""}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"local":"Az09_-"},"provider":"claude","access":"ask","plan":false}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"new":{"name":"n","base":"main","autoName":true}},"provider":"claude","access":"ask","plan":false,"prompt":"x"}}`,
		`{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w","autoName":true},"provider":"claude","access":"ask","plan":false,"prompt":"x"}}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err != nil {
			t.Errorf("%s: %v", raw, err)
		}
	}
}

func TestTeamVerbsAreUnknown(t *testing.T) {
	for _, raw := range []string{
		`{"type":"team.list","id":"1"}`,
		`{"type":"team.create","id":"1","teamId":"team-a1"}`,
		`{"type":"team.reset","id":"1","teamId":"team-a1"}`,
		`{"type":"team.delete","id":"1","teamId":"team-a1"}`,
		`{"type":"team.start","id":"1","lead":"a1","tasks":[]}`,
		`{"type":"team.stop","id":"1","lead":"a1","task":"t1"}`,
		`{"type":"team.merge","id":"1","lead":"a1"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: err = %v, want ErrMalformed", raw, err)
		}
	}
}

func TestASpecCannotNameATeamOrParent(t *testing.T) {
	for _, extra := range []string{`"team":true`, `"parent":"x"`, `"bot":{"role":"pm","team":"team-a1"}`} {
		raw := `{"type":"agent.create","id":"1","requestId":"r","spec":{"project":"/p","checkout":{"worktree":"/w"},"provider":"claude","access":"ask","plan":false,` + extra + `}}`
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: err = %v, want ErrMalformed", extra, err)
		}
	}
}

func TestServerCapsLackTeam(t *testing.T) {
	if slices.Contains(ServerCaps, "team.v1") || slices.Contains(ServerCaps, "bots.v1") {
		t.Fatalf("ServerCaps = %v", ServerCaps)
	}
}
