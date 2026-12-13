# Machine permission — Phase 2

Work in the shared `feat/machine-permission` checkout. No commit, push, stash,
reset, checkout, live services or extra build targets.

- [x] 0. Read the brief, settled design and current entry points; fetch upstream.
- [x] 1. Persist policy and project grants in `internal/statedb` migrations and a
  small `internal/machinepolicy` package. Existing hosts default to ask; local
  machine defaults to nothing. Add sentence-named tests for defaults, migration,
  persistence, grant scope and access ceilings before implementing each rule.
- [x] 2. Enforce remote operations in pocketd. Launches pass through
  `internal/mcp/tools_a.go` (`delegateTask`, `threadLaunch`, `onHost`), then
  `internal/orch/decide.go` and `internal/orchhost/orchhost.go` (`launchOn`).
  Messages/removals pass through tools, engine effects and `Host.forward`.
  `cmd/pocketd/hosts.go` adapts environments to `hosts.Manager`; environment
  link/unlink currently live in `internal/mcp/tools_b.go`. Gate agent operations,
  hide nothing machines, refuse without a capable owner client, always ask for
  link/unlink, use recorded names and log requester/approver. Test all decisions
  beside logic and add remote-operation e2e cases.
- [x] 3. Add owner-only `machine.policy.list` / `machine.policy.set` wire verbs
  (cap `machine-policy.v1`) and permission request metadata on the existing
  `permission.request` / `permission.resolve` frames. Follow `peer/check.go` and
  `wsserver/registry.go`; wire service in `cmd/pocketd/serve.go`. Add Go goldens,
  protocol schemas and iOS Wire round-trip support for every new frame.
- [x] 4. Rename the three environment entries in the MCP table
  (`internal/mcp/tools_b.go`, `toolkit.go`) to `zoes_environment_*`, retaining
  callable hidden aliases. Test search/list exposure and old calls.
- [x] 5. Reuse `pocket/src/chat/permission.rs`, the composer's existing Ask and
  allow/deny commands, Enter and Esc. Render D8 verbatim, add Always for project
  and its chat line with Change opening selected Machines settings. Existing
  broker frames feed `agents/src/ask.rs` through `agents/src/event.rs`.
- [x] 6. Add D10 policy rows to selected-machine Settings in
  `pocket/src/settings/machines.rs`, following existing segmented controls.
  Changes go to pocketd; render authoritative replies. Hide Phase 4/5 controls.
- [x] 7. Run ordered lint/build/test checks from the brief, capture D8 and D10
  values with `.ui-review/fixture/capture.sh`, inspect every PNG and write
  `/tmp/one-sidebar/phase2-report.md` with changed files, frames, tests, output
  tails, captures, assumptions and unfinished work.

## Assumptions

- Highest access defaults to Ask, the smallest supported access.
- Per-project grants use pocketd's caller project identity; no agent-supplied
  project label or machine label establishes authority.
- Phase 2 does not send uncommitted files (Phase 4); the D8 file sentence is
  omitted when no files are sent.

The Always chat line uses a persisted `notice` item with `origin: "machine-grant:<id>"`; Change selects that machine in Settings.
