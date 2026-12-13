# Links between hosts — Phase 5

Shared checkout `feat/host-links`; upstream fetched before coding. No commit,
push, stash, reset, checkout, worktree, live service or user SSH changes.

## Tasks

- [x] 0. Spike the restricted key against a real localhost sshd with temporary
  host/client keys and authorized_keys. Test forced commands, task-only framed
  requests, shells, scp/sftp, local/remote/dynamic forwarding and revocation.
  Record evidence before implementing; stop if the candidate fails.
- [x] 1. Implement `pocketd link serve <id>` with bounded framed task requests,
  current-link checks, task ownership, target policy enforcement and audit logs.
- [x] 2. Add Mac-only, one-way lifecycle: source-generated 0600 private keys,
  restricted destination installation, 30-day idle expiry and immediate revoke.
- [x] 3. Route host agents' delegation start/follow/cancel over their direct link
  without the Mac; test target policy and access ceilings.
- [x] 4. Show D10's second card and direct-link toggles using authoritative
  pocketd state; capture on/off rows with the existing fixture.
- [x] 5. Add owner-only `host-links.v1` frames, Go goldens, protocol schemas and
  ZoesKit decoding.
- [x] 6. Run ordered checks and write `/tmp/one-sidebar/phase5-report.md` with
  results, output tails, captures, assumptions and unfinished work.

## Assumptions

- The spike uses a test-only framed task dispatcher before production task
  integration; it must establish sshd's actual security boundary first.
- For `-L` and `-D`, refusal means a forwarded connection cannot reach its
  destination. The client can bind a local listener before asking sshd.

- Direct links use ordinary POSIX SSH hosts with a directly reachable address.
  Windows, Boat and Mac-only SSH proxy routes are refused; no credential or
  proxy configuration is copied to the source.
- The Mac seeds the destination's per-source inbound policy from its selected
  destination policy and forwards later changes. The destination checks that
  local policy itself. Ask never silently allows a task while its owner is away.
- Named destinations use a direct link before the through-Mac path. Automatic
  placement retains Phase 4's machine set.
- One SSH session carries one task request, with a big-endian 32-bit JSON frame
  bounded at 128 MiB. Git transfer/result acknowledgement are parts of the
  start/follow task verbs; there is no generic exec or filesystem verb.
- Changes to a host's network address or SSH host key require setting its link
  up again. Direct links pin the key from the Mac's existing host connection.

## Spike result

Passed on macOS, OpenSSH 10.3p1 (LibreSSL 3.3.6). Evidence:
`/tmp/one-sidebar/phase5-spike.log`, `internal/hostlink/spike_test.go`.

The source key is generated in the temporary source directory, mode 0600;
only its public key is installed at the destination. The destination has a
temporary HostKey, AuthorizedKeysFile and random localhost port. The installed
line uses `restrict,command="<fixture pocketd> link serve spike"`.

- `ssh ... true` reaches only the forced command. Framed start/follow/cancel
  requests work; shell/read/traversal verbs fail.
- Interactive PTY, modern/legacy scp, sftp, remote TCP forwarding, local TCP
  forwarding, SOCKS forwarding and Unix-socket forwarding are refused.
- Removing the key line refuses new authentication. Revoking the fixture id
  refuses the next request on an already authenticated channel. Production
  must check revocation per request, not just at authentication.
- Local/SOCKS listeners can bind; sshd refuses their forwarded channels. Unix
  socket refusal has a generic client error but an explicit sshd refusal log.

The helper is a task protocol fixture. The production integration test now
passes: three scratch pocketds, a real localhost sshd, the Mac pocketd stopped,
uncommitted code sent from vps1, a task on vps2, its result fetched as a branch,
and destination revocation refusing the same source key. It also checks the
destination's access ceiling, a live Nothing policy and cancellation. Evidence:
`/tmp/one-sidebar/phase5-direct-e2e.log`.

## Verification

All requested checks completed. Desktop fmt/build/Clippy/workspace tests,
pocketd formatting/vet/staticcheck, protocol (387 tests), ZoesKit and the final
focused security/production-sshd rechecks pass. Every non-e2e Go package passes.
The full Go e2e run retains the same four baseline failures documented in the
Phase 4 report (usage, Claude naming/title preservation and upgrade fixture).
No test was weakened. On/off D10 captures were opened and inspected.

Report: `/tmp/one-sidebar/phase5-report.md`.
