# Zoes Bot Task Inbox

Implementation plan for the native desktop app and pocketd. Reviewed against `origin/main` at `d52be4ac` on 2026-12-18.

When Zoe delegates work, the owner can open **Tasks**, see what needs a decision, inspect a worker's progress and discuss that particular task. Answering a question in Chat, Overview or Activity resolves the same request everywhere.

The design reference is the local [Bots prototype](../../.ui-review/prototypes/zoes-bot/index.html) and its [task views](../../.ui-review/prototypes/zoes-bot/tasks/ui.js). The sample tasks, file paths and test results are fixtures. Production uses the worker's recorded data. Zoes Board, ticket creation and the worker scheduler stay unchanged.

## 1. Task identity and status

Use one row per orchestrator delegation, keyed by `(botId, taskId)`. A queued task can have no child yet. Two follow-ups can share a child session and still have different task IDs, histories and drafts. Keep the host identity attached when routing requests.

| Inbox group | Rule in priority order | Row preview |
| --- | --- | --- |
| Done | `completed` | Worker summary or completion time |
| Failed | `failed` | Recorded failure reason |
| Stopped | `cancelled` | Stop time |
| Needs you | Live question, permission or queued with `queuedFor=start` | Question, requested action or Start prompt |
| To do | Other queued work | Waiting for a worker slot |
| Working | `starting` or `working` | Current step or Starting |

Display groups in the order **Needs you, Working, To do, Done, Failed, Stopped**. Hide empty groups. Sort within a group by creation time descending, then task ID. Count a task once even with several pending requests. Keep failures visible separately so a failed run cannot look successful.

Proposed product choices beyond the prototype are the Failed group, counting manual Start under Needs you, and keeping comments separate from commands. A comment alone never approves a permission, starts a new turn or reopens a completed task.

## 2. Technical solution

### List and live updates

- Follow `delegatedBy` in `packages/pocketd/internal/wsserver/botactivity.go`. Resolve the bot's parent sessions with `Bots.AgentsOf(botID)`, select their delegations, and exclude hand-offs with a target bot or `Home()`. Apply the worker predicate before paging. Include previous Home chats and queued tasks. The mixed bot activity feed has a 200-entry limit and the desktop's `bot_delegations` stops at a new chat, so neither provides the complete Inbox.
- Keep `delegations` authoritative. Build a compact list projection from the same fields as `WireDelegation` in `wsserver/orchestrator.go`. Resolve live asks for running workers only. Batch reads for visible previews and query aggregate counts across all matching workers. Avoid loading each worker's transcript or calling `Store.Work` for every historical row.
- Use one grouping function on the server for counts, filters and rows. Share its fixtures with the Rust view tests. Leave the existing Chat `Phase` and grouping semantics intact.
- Subscribe before reading the initial page, following `activityVerb`. Coalesce changes from delegation, request and comment updates. Send an invalidation for the affected bot and task after commit. Refresh counts and affected pages, including the detail pane if selected. Subscribe only while the bot is visible. On reconnect fetch a fresh snapshot. Ignore responses for superseded requests or a different bot.
- Reuse the authorization and linked-host routing of `orchhost/botwork.go` and `wsserver/bottask.go`. The host that owns the delegation validates `botTask(botID, taskID)` and the worker predicate on each detail read and write. Resolve a remote child's timeline through its host with the same task bounds. If unreachable, keep the last data marked stale and offer retry.

### Overview and Activity

Keep `proto.MaxSteps = 5` for Chat. Load detail on selection. Reuse the brief, summary, branch, PR, diff, question and permission data used by `pocket/src/bots/panel/worker_log.rs`. For Overview, read the latest complete task list using the selection in `orch/work.go` before `listSteps` truncates it. With tool activity alone, show the current operation and omit an unknown checklist total.

For Activity, assemble a paged timeline from retained records, newest first.

| Source | What to show |
| --- | --- |
| Delegation | Creation, queue reason, worker, branch, final summary or failure |
| Worker timeline items | Recorded task-list updates, tool calls, changed paths and reported results |
| Requests and recorded answers | Question, available decisions, outcome and time |
| Task comments | Author and message, using the same comment ID as Comments |

- Filter worker items by child ID and the task's creation and settlement bounds as in `Store.Work`. Prefer explicit task or turn attribution when available. Exclude ambiguous records from overlapping work. A queued task can still show its creation and comments.
- Give events stable IDs derived from source and record ID. Merge updates to the same call in place. Link an ask to its recorded resolution by request ID. Collapse repeated unchanged checklist entries. Use a cursor over `(timestamp, eventId)` and merge by ID when loading older events.
- `orch/sink.go` updates items in place. Show the latest retained version of a call and only milestones with recorded timestamps. Historical intermediate states that were overwritten cannot be reconstructed. If detail is missing, show the available summary. Never infer a test count from a successful shell exit.
- Return only displayable fields, with bounded excerpts and existing redaction rules. Keep tool inputs, raw terminal streams and hidden model output out of the response.

### Comments and decisions

Add one table in the next `packages/pocketd/internal/orch/migrations/` migration. Keep comments with the task's owning store. No task or timeline copy is required.

```sql
CREATE TABLE task_comments (
    task_id TEXT NOT NULL,
    id TEXT NOT NULL,
    author_kind TEXT NOT NULL CHECK (author_kind IN ('owner', 'bot')),
    author_id TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (task_id, id)
);
CREATE INDEX task_comments_page ON task_comments (task_id, created_at DESC, id DESC);
```

- The desktop creates a stable comment ID before sending. Derive author and time on the server. Reject blank or oversized text. Retry with the same ID and return the existing row for an identical write. Reject conflicting reuse. Keep failed text editable. Clean up comments in the same transaction as delegation removal in `orch/store.go` and on bot deletion.
- Register scoped read and post tools through `internal/mcp/tools_bots.go` for the bot to read a task discussion and reply. Derive the bot via `callerBot`. Restrict a worker to its own task. Both owner and bot writes use the same store method and update both tabs. Give the bot access to the discussion during its next turn. Do not copy every Chat message into Comments.
- Extract the existing question and permission controls from `bot_chat/question.rs` and `bot_chat/threads.rs` for reuse. Match worker permissions with `worker_permission` and manual Start with `start_request` (parent and task ID). A shared parent alone cannot identify the right worker. Share pending state by request ID. Use `Outbox.answer` or `Outbox.resolve` through `permission.resolve`. Disable duplicate submissions, reconcile against the server and refresh an expired request. The reply composer always posts a comment.
- Follow current retention for v1. `Store.Prune` removes closed non-Home sessions and associated delegations after 15 days. Longer-lived task discussions would require a separate retention decision before release.

### Proposed wire contract

Negotiate a new `bot.tasks.v1` capability on client and host links. Older peers keep the existing worker log. These messages are additions to the protocol.

| Message | Request | Result |
| --- | --- | --- |
| `bot.tasks.list` | `botId, group?, cursor?, limit` | Counts for every group, rows, next cursor. A count-only read supplies the Chat badge |
| `bot.task.detail` | `botId, taskId` | Overview, current request references, comment count |
| `bot.task.activity` | `botId, taskId, cursor?, limit` | Events with ID, time, kind, title, optional detail, file and result, plus next cursor |
| `bot.task.comments` | `botId, taskId, cursor?, limit` | Comments and next cursor |
| `bot.task.comment` | `botId, taskId, commentId, text` | Canonical saved comment |
| `bot.tasks.changed` | Server push | `botId, taskId` and affected sections |

Use opaque cursors tied to bot, task or filter and the last sort key. Cap page size server-side. Reset list paging when a task changes groups. Add validation and fixtures in `packages/pocketd/internal/proto`, TypeScript codecs in `packages/protocol`, Rust handling in `packages/desktop/crates/agents` and Swift wire coverage in `packages/ios/Packages/ZoesKit`. Only the desktop needs a new screen.

## 3. Native desktop implementation

Under `packages/desktop/crates/pocket/src/`, add `Tab::Tasks` in `bots/tab.rs`, route it in `bots/page.rs` and isolate the views in a new `bots/tasks` module. Keep loaded records in `agents` and transient UI state in the bot screen.

- **Entry points.** Add Tasks with a Needs you count to the bot header. Open a specific task from the Chat worker card or inspector. Preserve Chat draft and scroll when returning. Keep the worker log's PR, review and branch actions reachable.
- **Inbox.** Preserve the existing bot sidebar. Use the prototype's compact list, status icons, group counts, All tasks filter, timestamp and preview. At narrow widths switch between list and detail with Back. Support previous and next within the active filter. After a decision keep the selected task in All tasks. In a filtered list select the next matching row or show the empty state.
- **Detail.** Show worker, branch, title, status and three tabs. Open the latest event and pending decision by default. Expand individual events independently. Store expansion by event ID and drafts by bot and task. Keep the comment composer available on every tab. Avoid resetting scroll when background updates arrive.
- **Visual checks.** Match light and dark themes, compact spacing and 6–8 px corners. Map the prototype's Linear status symbols to native theme assets, with text labels. Keep To do, Working, Needs you and Done distinguishable without color. Verify loading, empty, offline, failed send and removed task states.

## 4. Delivery and acceptance

| Order | Work | Exit check |
| --- | --- | --- |
| 1 | Worker query, grouping, protocol and host routing | Queued workers appear before they have a child. More than 200 tasks page correctly. Counts exclude other bots, hand-offs and Board entries |
| 2 | Native Tasks page, Chat links and Overview | Open the correct task from Chat, filter it, switch bots and return without losing selection or drafts |
| 3 | Activity, live requests and decisions | Inspect more than five steps. With two workers waiting, answer one in Activity. Chat and the badge update immediately and the other request stays open |
| 4 | Migration, owner and bot comments | A retry saves one comment. Both tabs agree after restart. A different bot cannot read or write the discussion |
| 5 | Integration and visual verification | Exercise a linked host, reconnect, stale request, old daemon, cleanup, keyboard navigation and narrow layout in both themes |

Run checks from the repository root as each slice lands.

```sh
pnpm --filter @pocket/protocol typecheck
cargo check --manifest-path packages/desktop/Cargo.toml -p agents -p pocket
(cd packages/pocketd && go vet ./internal/orch ./internal/orchhost ./internal/proto ./internal/wsserver ./internal/mcp)
(cd packages/pocketd && go test ./internal/orch ./internal/orchhost ./internal/proto ./internal/wsserver ./internal/mcp)
cargo test --manifest-path packages/desktop/Cargo.toml -p agents -p pocket task_inbox
pnpm --filter @pocket/protocol test
swift test --package-path packages/ios/Packages/ZoesKit --filter GoldenTests
```

Name the new Rust test modules `task_inbox` so the filter runs them. Add desktop capture fixtures in `pocket/src/capture/bots.rs`. Verify with a real delegation that pauses for input, resumes, receives a comment and completes. Confirm the decision, comment and final result remain attached to that task after reopening the app.
