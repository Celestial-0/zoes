# Zoes bot module: plan

Branch `zoes-bot-module`. Prototype: `.ui-review/prototypes/zoes-bot/` (`index.html`, `components.html`, `ORCA-FEATURES.md`).

## Decisions

- **Many harnesses.** A bot runs on Claude Code, Codex, Cursor, OpenCode, Hermes Agent, Antigravity or Pi, and the owner can switch it at any time. ADR 0009 is revised in place: `docs/adr/0009-bots-run-on-the-harness-the-owner-picks.md` (was `…-bots-are-claude-code-plugin-agents.md`).
- **Copy code from `origin/dev`, don't cherry-pick.** Apply dev's delta since the merge-base as one change that names the dev sha (phase 1), then change it here. Don't copy `docs/adr/0009-*`: ours is the revised one.
- No editing or deleting sent messages, anywhere (owner's call, 2026-12-10).
- A group is only a folder of bots in the sidebar, one folder per bot; never a group chat. Dev's many-to-many groups with shared folders and GitHub identity are cut back to that.
- **Code work goes to workers, as Orca does.** The bot starts a worker (a session on an allowed harness) in its own git worktree; the worker changes code and opens the PR, which comes back to the bot. No Board ticket in between. Dev's guard stays (no merge, no push to main, no tags, no production deploys).
- **Each bot picks its computer** (This Mac or a linked host), and its workers run there.
- Only bots hand off. The owner's `@Name` is a mention; the bot they're talking to decides to hand on, and the other bot gets it from that bot.
- Unread is a highlight, never a number. New bot = mascot + colour + name. No progress bars.
- Deleting a bot asks first, then deletes for good. No undo.
- An automation a bot creates is saved off; its chat card asks the owner to turn it on.
- No bot reactions (no 👀 pickup) and no issue cards.
- **One branch for everything,** checked out from `origin/main`.

## POC mode (owner, 2026-12-10)

Goal is a fast build the owner can click and give feedback on. Until the owner says otherwise:
- Build only (`cargo build -p pocket`, `go build ./...`); no full `cargo test`, `go test ./...`, clippy, `swift test` or code review on each change.
- Run a single targeted test only when a change is risky or a test pins the exact thing changed.
- The full check list in CLAUDE.md runs once, before the owner asks for a commit or PR.

## Phases

| # | Plan | Needs | Size |
|---|---|---|---|
| 1 | [Branch from main and copy dev's bots](2026-12-10-zoes-bot-p1-branch-and-copy.md) | — | M |
| 2 | [Bend dev's backend to our decisions](2026-12-10-zoes-bot-p2-align-backend.md): workers open PRs, groups as folders | 1 | M |
| 3 | [Desktop Bots screen from the prototype](2026-12-10-zoes-bot-p3-desktop-ui.md) | 1, 2 | L |
| 4 | [Chat gaps in pocketd](2026-12-10-zoes-bot-p4-chat-backend.md): history per bot, unread, pause holds, Stop, card links, files | 1 | L |
| 5 | [Bots on any harness](2026-12-10-zoes-bot-p5-harnesses.md) | 2 | L |
| 6 | [A bot runs on the computer the owner picks](2026-12-10-zoes-bot-p6-computers.md) | 2, 5 | L |
| 7 | [Smaller additions and later items](2026-12-10-zoes-bot-p7-later.md) | 3, 4 | S–L each |

Phases 3 and 4 can run side by side. Before running the prototype's test scripts, the owner reviews; nothing is committed, pushed or opened as a PR until the owner asks.
