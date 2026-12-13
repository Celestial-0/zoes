# Sharing work — Phase 4

Shared checkout `feat/share-work`; upstream fetched and read before coding. No commit, push, stash, reset, checkout, extra worktree, or live service changes.

## Tasks

- [x] 0. Read the brief, design, ownership rules, preceding phases and upstream. Trace `internal/mcp/tools_a.go` → `orch/decide.go` → `orchhost.launchOn`, `internal/move` pack/send/place, `sysstat.Stats`, and desktop `delegated/{panel,session,reports}.rs`.
- [x] 1. Named-machine code and results. Extend `internal/move` to negotiate bundle prerequisites against the destination, snapshot without changing the caller's index, place a task worktree, compare the returned tree to its starting snapshot, fetch `zoes/task-<name>` without merging, and remove the remote worktree only after success. Connect to `orchhost` launch and completion. Tests first: only missing objects, uncommitted edits, send failure, branch validation/collision, no changes, cleanup/fetch failure, large bundle permission.
- [x] 2. Placement and queue. Add pure placement over `sysstat` readings, eligibility, running counts and limits; reserve immediately and persist FIFO requests in pocketd.db. Connect `environmentId: auto` through MCP/orch; omitted environment stays local. Tests first: every filter, memory/CPU ordering, caller tie, ten simultaneous placements, limits, FIFO/restart.
- [x] 3. Settings and wire. Pocketd owns memory-derived limits (1–32) and per-host through-Mac toggle, off by default. Add owner-only settings verbs, capability, snapshots and pushed updates in `proto`, `peer`, `wsserver`, `statedb`; golden JSON, protocol schemas and iOS ZoesKit Wire decoding. Desktop `agents` decodes authoritative state and `settings/machines.rs` renders D10 row 3 and only the host toggle.
- [x] 4. Host requests. Carry requests/replies on the Mac's existing authenticated host connection, without addresses or credentials; authenticate source by connection, check toggle and target policy (including local Nothing), cap access and log requester/authorizer. Tests first: off, local Nothing, enabled, hostile paths/text.
- [x] 5. Delegated UI. Extend delegation summaries and desktop `agents/delegations`; render D9 machine icon/name, report branch/no changes, and conditional auto explanation in `pocket/delegated`. Reuse Phase 2 permission card for >50 MB size approval. Preserve unreachable text. Extend strict `.ui-review/fixture/fixture.ts`, capture every required state under `/tmp/one-sidebar/phase4-shots`, inspect PNGs.
- [x] 6. Verification and report. Run formatting, lint/type checks, related tests, then all brief checks (one desktop target). Add pocketd e2e for uncommitted transfer/result branch and ten concurrent auto tasks. Report files, frames, tests, check tails, captures, assumptions and unfinished work to `/tmp/one-sidebar/phase4-report.md`.

## Wire frames

Cap `share-work.v1`:

- `machine.tasks.list`: owner snapshot and pushed updates, `items: [{machineId, limit, throughMac}]`.
- `machine.tasks.set`: owner-only, `settings: {machineId, limit, throughMac}`; integer limit 1–32; local `throughMac: true` refused.
- `task.bridge`: owner-only, `enabled`; the Mac enables the host's outbound request path over its existing authenticated connection.
- `task.request`: host → Mac on that connection, `requestId`, `caller`, `machineId`, `agent`, optional `model`/`effort`, `title`, `brief`. The connection supplies the source host identity; caller metadata comes from its agent snapshot.
- `task.result`: Mac → host, owner-only, `result: {type, requestId, machineId, machineName, summary, branch?, error?}`. Returned branches must be safe `zoes/task-…` refs.
- Existing delegation frames gain optional `machineName`, `placedAuto`, `resultBranch`; `environmentId` records the selected machine once launched.
- Existing machine permission requests gain optional `bytes`, `files`; `action: send` always requires a one-time owner card, including under Run tasks or a project grant.

New Go goldens, protocol schemas and ZoesKit decoding cover these frames.

## Assumptions

- Empty machine id denotes this Mac, matching Phases 2 and 3.
- `CallerMemoryTolerancePercent = 10`: keep work on the caller when it has at least 90% of the best candidate's available memory.
- Reserve one estimated agent's memory at placement, before process stats catch up. Use a named 2 GiB budget and default limit `clamp(total memory / 2 GiB, 1, 32)`; this is a conservative initial estimate, not a measured universal agent footprint.
- Reject an ineligible explicit destination; queue auto requests only when otherwise eligible machines are full.
- Zoes Cloud remains excluded until pocketd links it, as the settled plan requires.

## Verification notes

The implementation also fixes shared login-environment mutation in Phase 3's local host adapter: concurrent packs otherwise used each other's scratch indexes. A failing regression test pins this before switching to `slices.Concat`.

Queued placement launches resume after restart; cancellation removes their reservation and prevents later launch. Existing busy sessions count alongside immediate reservations. CPU ordering uses tick deltas from a rolling minute (available history while warming up).

Final report: `/tmp/one-sidebar/phase4-report.md`. Required checks completed; known baseline e2e failures and passing regression rechecks are recorded there.
