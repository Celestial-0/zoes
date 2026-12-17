# Phase 1: data model

> **Status: done** (2026-12-14, #738), tasks 1.1–1.10.

> **UI changes: none.** This phase only adds data. It unlocks the pinned strip (4.1), the job line (4.7, 5.11), multiple projects and New work in the new-bot steps (7.4), and the settings sheet's fields (7.5).

Add the fields and tables the design needs, and nothing else. Every change is additive: an old client still decodes, and an old pocketd simply leaves a field out.

Where the code goes:
- **Protocol:** `packages/protocol/src/bots.ts`, with tests in `packages/protocol/test/bots.test.mjs`.
- **Go side:** `packages/pocketd/internal/proto/bots.go` and the golden files in `internal/proto/testdata/golden/{client,server}`.
- **Store:** `internal/botstore`, with migrations in `internal/statedb/migrations`, starting at `039_`.

## Tasks

### 1.1 A bot works in many projects
- **Store:** add table `bot_projects (bot_id, project_id, position)`. Migration 039 copies each `bots.project_id` into it as position 0, and `bots.project_id` stays as the first project.
- **Protocol:**
  - `BotInfo.projects: string[]` (project paths, in order). `project` stays, holding the first one, for old clients.
  - `BotPatch.projects` replaces the list.
  - `bot.create` takes `projects`.
- **Where work runs:** the Home chat starts in the first project. A worker names one of the bot's projects; any other is refused with a plain error. That check is enforced in phase 3.
- **Done when:** a golden file covers a bot with three projects, and the store round-trips the list.
- **Design:** `newbot` (step 3 shows "zoes +2") and `edit` (the Projects row).

### 1.2 Pin a bot to the top
- **Store:** column `bots.pinned_at INTEGER`. `NULL` means not pinned.
- **Protocol:** `BotInfo.pinned: boolean` and `BotPatch.pinned`. The order is pin time, oldest first.
- **Open question:** what happens to a fourth pinned bot (README, question 1).
- **Design:** `side` (the strip under Zoe), the menu's "Pin to top", and the `edit` switch "Shows in the strip under Zoe".

### 1.3 Job, apart from instructions
- **Today:** the job is the first paragraph of `SOUL.md` (`botstore/botedit.go`).
- **Protocol:** `BotInfo.job` is that paragraph. `BotPatch.job` rewrites only that paragraph. Instructions are the rest of `SOUL.md`, read and written through `bot.file.read` and `bot.file.write` as they are now.
- **Design:**
  - The hero line in `panel`.
  - "What it's for" in `first`.
  - The role line on the `made` card.
  - The Job and Instructions fields in `edit`.

### 1.4 How new work starts
- **Protocol:** `BotInfo.newWork: "now" | "ask"` and `BotPatch.newWork`. The default is `"ask"`.
  - The two values are worded "Starts right away" and "Asks before starting" in the two-line menu.
  - `codeWork`, `tickets` and the other ticket fields stay as they are.
- **Behaviour** is in task 3.5.
- **Design:** `newbot` (step 3), `edit` (New work) and `menus` (the two-line "New work" menu).

### 1.5 Folders a bot keeps to
- **Protocol:** `BotInfo.folders: string[]` (globs relative to the project, such as `apps/web/**`) and `BotPatch.folders`. An empty list means anywhere.
- These only flag a change, they never block it. Edits outside the folders show up on the merge-check card (task 3.7).
- **Design:** `edit` (Folders: "Edits outside these get flagged before merge") and `proof`.

### 1.6 Commands a bot runs without asking
- **Store:** table `bot_allow (bot_id, rule, added_at)`. A rule is the command text with an optional trailing `*`, such as `pnpm vitest run apps/web`.
- **Protocol:** `BotInfo.allow: string[]` and `BotPatch.allow`, which replaces the list (Remove in settings sends the list without that rule).
- **Behaviour** is in task 3.4.
- **Design:** `edit` (Runs without asking, with Remove) and `allow` ("Always for Scout").

### 1.7 Reactions and pinned messages
- **Store:** table `bot_marks (bot_id, agent_id, item_id, kind, value, at)`.
  - `kind` is `react` (value: one of 👍 ❤️ 🎉 👀 ✅ 🙏) or `pin` (empty value).
  - The key is `(bot_id, agent_id, item_id, kind, value)`.
  - Only the owner writes marks, and a bot never reacts.
- **Protocol:** `bot.marks` (server), with `{botId, marks: [{agentId, itemId, reactions: string[], pinned: boolean}]}`. It is sent on `bot.open` and after each change. The verbs are in task 2.1.

### 1.8 What a message replies to
- **Store:** table `bot_replies (agent_id, item_id, to_agent_id, to_item_id, snippet)`.
- **Protocol:** the owner's timeline item in a bot chat carries `replyTo: {agentId, itemId, snippet}`. It is written by task 2.3.

### 1.9 Mark as unread
- **Protocol:** `bot.read` takes an optional `unread: true`. This moves the mark back to just before the bot's latest message.
- The rule that the mark only moves forward still holds for plain reads (`wsserver/bottimeline.go` `markRead`).

### 1.10 Correct the avatar field
- `BotInfo.avatar` is documented as "an emoji". The desktop writes `mascot:<accessory>:<colour>` (`ui/src/mascot.rs` `Look::decode`). Document the real format in `bots.ts` and in the Go struct.

## Checks

- Run the protocol package's golden tests and `bots.test.mjs`.
- Run the botstore tests for each new table: round-trip, and delete cascades when a bot is deleted.
- Run the migration test from an empty database and from one at `038`.
