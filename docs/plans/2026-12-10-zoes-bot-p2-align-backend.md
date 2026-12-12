# Zoes bot, phase 2: bend dev's backend to our decisions

Part of `2026-12-10-zoes-bot-module.md`. Needs phase 1. Everything here changes dev's behaviour to match what the owner decided; nothing new is built.

## 1. Workers change code and open the PR (Orca's model)

Today (dev): `internal/bots/rules/base.md` says "Code changes go to the Board as tickets" and a worker only checks out, builds and tests.

- Rewrite those rules: for code work the bot starts a worker with `delegate_task` (no `bot`), in its own worktree off the default branch; the worker edits, commits, pushes its branch and opens the PR; its last reply names the PR.
- `file_ticket` stays as a tool the owner can turn on per bot, off by default (`BotPatch.tickets`).
- The guard is unchanged: no merge, no push to the default branch, no tags, no production deploys.
- Update the soul templates under `internal/bots/templates` that tell a bot to file tickets.

## 2. Groups are folders

Today: a bot can sit in many groups; a group has a shared folder, a GitHub identity, and notes live sessions on rename or move.

- One group per bot: `group.update` refuses a member already in another group, or moves it (decide by reading the desktop's needs; moving is what the sidebar's drag does). Add `group.move` (bot, group or none) as one step.
- Keep the shared folder and identity in storage but stop showing them; leave the notes to live sessions.
- Order: bot order and group order stay client-side in `desktop.json`, like the project order. No reorder verbs.

## 3. Only bots hand off

Already dev's model. Check nothing on the owner's prompt path parses `@Name` into a hand-off.

## 4. Delete asks first, and is final

Dev's `bot.delete` is already final (trashes the folder, deletes wakes, forgets connector secrets). Nothing to change in pocketd; the confirm lives in the client.

## 5. A wake a bot makes waits for the owner

Already dev (`mcp/tools_b.go:70`, saved paused). Make the `schedule_task` tool result carry the automation id so the chat card can turn it on (shared with phase 4 item 5).

## 6. Remove what the owner dropped

- No message editing or deleting beyond what dev's queue already does (`queue.edit` / `queue.cancel` on messages still waiting). Nothing to build.
- No auto 👀 reaction, no issue cards: nothing to build.

## Tests

- Rules: a golden of the preamble a bot gets, with tickets off and on.
- `orch`: a bot's worker with code work gets its own worktree and is not refused; `file_ticket` refused while tickets are off.
- Groups: moving a bot between folders in one call; a bot never ends up in two.
- Goldens in Go, TS and Swift for `BotPatch.tickets` and `group.move`.

## Done when

The repo's checks pass, and a bot asked for a code change on a fixture repo starts a worker that pushes a branch and opens a PR (run against a test repo, never a real remote).
