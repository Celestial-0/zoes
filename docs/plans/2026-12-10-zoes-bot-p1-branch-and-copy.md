# Zoes bot, phase 1: branch from main and copy dev's bots

Part of `2026-12-10-zoes-bot-module.md`. No behaviour of our own yet: this phase only lands dev's bots on today's main.

## Facts (2026-12-10)

- `origin/main` `fdd39b89f`; `origin/dev` `7610b1ec5`. Merge-base `9934ac62c` (dev last merged main at 0.1.86, #659).
- Since the merge-base, dev changed 911 files and main 804. 500 are touched by both: 336 ended up identical on both sides, 164 differ and need a three-way merge (66 in `pocket`, 40 in the iOS kit, 9 themes, 8 `agents`, the rest in pocketd and protocol). 411 files changed only on dev.
- Dev is almost all bot work. What rides along and isn't bots: darker greys and a danger fill that pass AA (#684), Settings › Machines redesign follow-ups, a secret store over the OS keyring, the capture CI workflow, dimmed window behind modals.
- Migrations: main stops at `014_board_labels.sql`; dev adds `015`–`027`. No number clash today; check again at copy time.
- Main removed the Bots page from the sidebar, rail and palette (#644).

## Steps

1. **Branch.** `git checkout -B zoes-bot-module origin/main`, carrying the untracked prototype, the revised ADR 0009 and the `docs/plans/2026-12-10-zoes-bot-*` files. One branch for the whole module, no stacked branches.
2. **Copy dev's delta, not its commits.** `git diff 9934ac62c 7610b1ec5 -- . ':!docs/adr/0009-*' | git apply -3 --index`. Dev-only files land as they are; the 164 shared files get three-way merges.
3. **Resolve the 164 conflicts** by hand, file by file. Rule: main wins for anything not about bots (it is newer and shipped); dev wins for bot code. Note in the commit body each file where both sides were kept.
4. **Keep the riders** (greys, keyring store, Machines follow-ups) unless one fights main; list any dropped in the commit body.
5. **Hide dev's Bots page** behind the same switch main used in #644, so the app looks like main until phase 3 replaces it.
6. **Checks** from `packages/desktop`: `cargo fmt --all`, `cargo build --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; pocketd `gofmt`, `go vet`, staticcheck, `go test ./...`; protocol goldens; `swift test` on the iOS kit; pushrelay typecheck and tests.
7. **Smoke** with `/verify-anywhere`: the app starts, sessions and the Board work as on main, pocketd migrates an existing `state/pocketd.db` to 027 without loss.

## Done when

- All checks pass, and the smoke run matches main.
- One commit, "copy bots from dev 7610b1ec5", whose body lists the conflict decisions. Not committed until the owner asks.

## Risks

- A main fix silently reverted by a dev-side pick in a shared file. Mitigation: after resolving, `git diff origin/main -- <file>` for each of the 164 and read that every hunk is bot work.
- Migration numbering if main adds `015` before the copy lands: renumber dev's, as dev already did once ("number the bots migrations after main's ticket migrations").
