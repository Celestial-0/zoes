# Moving a session

Implements decisions 22–28 and D3/D6 of `2026-12-12-one-sidebar-all-machines.md` on `feat/move-session`. Upstream fetched before reading; Phase 2 remains the base. No commit, push, stash, reset, checkout, extra worktree, or live app/daemon changes.

## Tasks

1. [x] Port the handoff primitives and their behaviour tests to `packages/pocketd/internal/move`: host operations, checks, pack, place, Prepare, transcript, summary. Reuse guarded git, registry origin matching and authenticated host clients. Test scratch indexes, ignored files, branch conflicts, rollback, traversal and transcript paths on temporary repositories.
2. [x] Save moves and held messages in `internal/statedb/migrations/018_session_moves.sql`. Implement a coordinator in `internal/move` with waiting → packing → sending → opening → moved / failed, durable step results, idempotent opening and delivery, retry and cancellation. Test restart at every boundary, failures, no duplicate delivery, waiting on asks/children and stop-now.
3. [x] Connect the coordinator to `cmd/pocketd/serve.go`, agent registry, orchestrator, launcher and `internal/hosts`. Use stable request ids for opening and sending; stop the old agent only after opening succeeds. Gate agent requests through machine policy action `move`; record requester and authorizer. Add clientless/restart/return e2e tests in `packages/pocketd/e2e`.
4. [x] Add owner-only `session-move.v1` frames in `internal/proto`, `internal/peer`, `internal/wsserver`; initial snapshot plus pushed state. Add golden JSON, `packages/protocol` schemas, desktop `agents` decoding/outbox and ZoesKit Wire decoding. Test capability and scope refusal, malformed paths and golden round trips.
5. [x] Replace desktop execution in `pocket/src/handoff.rs` with daemon state. Implement D3 picker choices and D6 waiting/held message, progress, moved divider, old-folder reveal/delete and failure/retry in feature components. Keep one sidebar session and follow its destination. Delete Rust made unused, retain Boat/project setup dependencies still used. Test plain state logic beside it.
6. [x] Extend `.ui-review/fixture/fixture.ts` and capture strict daemon states using `.ui-review/fixture/capture.sh`: picker, waiting plus held bubble, moving, moved from this Mac, moved from host, failed. Save and inspect each PNG under `/tmp/one-sidebar/phase3-shots/`.
7. [x] Run required checks in order: formatting/lint/types, related tests, full workspace checks. Keep a single desktop target directory. Write `/tmp/one-sidebar/phase3-report.md` with files, frames, tests, check tails, captures, assumptions and unfinished work.

## Wire frames

All move verbs require an owner connection and `session-move.v1`.

- `session.move`: `requestId`, `agentId`, `machineId`, `now` (false waits for a running turn).
- `session.move.list`: snapshot request; `session.move.list` response contains saved moves.
- `session.move.now`, `session.move.cancel`, `session.move.retry`: `requestId` identifies the saved move.
- `session.move.delete`: `requestId`, `force`; deletes only the recorded old worktree, checks its fingerprint before force.
- `session.move.update`: saved move, including current step, source/destination, sizes/counts, held messages, error, new agent id and old-folder deletion state.

Owner ops on that link: `session.move.guard` (`agent`, `key`, `cmd`: wait/freeze/release/complete); `session.move.busy`, `session.move.stop` and `session.move.close` (`agent`; close waits for exit, retains the old worktree and checkpoints it); `session.move.metadata` (`agent`, `text`, `pinned`); `session.move.checkpoint` (flushes the native session snapshot before a durable move boundary); `git.origin` (`path`, strips credentials on the source); `fs.fingerprint` (`path`, hashes file metadata without following symlinks).

Internal host work uses the existing authenticated pocketd link and owner filesystem/exec and launch operations. No credentials, keys or agent forwarding cross machines.

## Assumptions

- A cancelled waiting move is removed from the active move snapshot; its held messages return to the source through the same idempotent delivery path.
- Restart recovery uses saved step results. An explicit retry waits for the source and packs it again, since the user could edit it after a failure.
- `machineId: ""` denotes this Mac, matching machine policy and host routing.
- Moving back leaves the old checkout intact; if it still has the branch checked out, the new worktree uses a branch suffixed by the move id.
- Only the recorded source worktree can be deleted; a project's main checkout is never offered for deletion.

## Validation

Desktop: `cargo fmt --all`, `cargo build --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

pocketd: `gofmt -l .`, `go vet ./...`, `staticcheck ./...`, `go test -p 1 -timeout 30m ./...` including e2e. Report the brief's known baseline failures without changing them.

Protocol: `npm test`, remove generated `package-lock.json`. ZoesKit: `swift test -Xswiftc -warnings-as-errors`.
