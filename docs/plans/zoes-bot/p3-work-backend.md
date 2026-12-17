# Phase 3: work backend

> **Status: done** (2026-12-15), including 3.8 through the desktop's existing PR composer.

> **UI changes** are in the worker log for 3.8. The backend unlocks:
> - the ask card and the waiting tray (6.1, 6.2);
> - worker rows with steps (6.4);
> - change size (6.5);
> - the merge check (6.6);
> - hand-offs (5.10);
> - the worker log (7.3);
> - Always for this bot (6.1, 7.5).

Workers, asks, hand-offs and merging, as the design's cards show them.

Where the code is:
- **Workers:** delegations, `protocol/src/orchestrator.ts` `Delegation`; `pocketd/internal/orch`.
- **The bot's tools:** `internal/bots`, `internal/mcp`.
- **Asks:** `permission.resolve` and `daemon/permission.go`.

## Tasks

### 3.1 Worker steps, summary and change size
- `Delegation` gains:
  - `steps: [{text, state: done|cur|todo|fail}]`: the last five, plus `earlier: number`.
  - `total?: number`, taken from the worker's own task list when it keeps one.
  - `branch`.
  - `diff {additions, deletions, files}`.
- Steps come from the worker session's task list. If it has none, they come from its tool calls, worded in pocketd as the activity line already is.
- `summary` (already there) holds "what it found".
- **Done when:** a finished worker shows "2 earlier steps", its last three, and "Step 5 of 5".
- **Design:** `workers` (done row), `marks` (step list and +/−), `workerlog`.

### 3.2 Why a worker is queued
- A queued delegation says why in `queuedFor: "slot"`, so the desktop can say "waits for a free slot".
- **Design:** `workers` (queued row).

### 3.3 Asks from workers, inline
- A delegation that waits on a permission carries `ask {requestId, agentId, command}` in its record, so the worker row shows the exact command with Allow, Always and Deny.
- Answering uses `permission.resolve` on the worker's session.
- The bot's own pending asks go into its chat as a timeline item, kind `ask`. It keeps the command and the answer after it is resolved ("Allowed once", "Denied"), and carries `of {n, total}` when several are waiting.
- **Design:** `allow`, `tray`, `workers` (waiting row), `workerlog`.

### 3.4 Always for this bot
- Every ask from a bot's Home chat or its workers, on any harness, offers option `bot-always` ("Always for <Name>").
- Choosing it:
  - allows this ask;
  - adds the command to `bot_allow` (1.6);
  - answers with a notice, so the desktop toasts "Saved to <Name>'s settings".
- Before an ask is shown, pocketd matches it against `bot_allow` and answers it itself. This covers ACP harnesses that only allow once (`acp/flavor.go`): pocketd answers each time.
- The harness's own "always" (Claude's suggestion) stays out of bot asks, so one place holds the rules.
- **Done when:** a rule saved from a Claude worker also lets a Codex worker of the same bot run that command without asking.
- **Design:** `allow` and `edit` (Runs without asking).

### 3.5 Asks before starting
- When `newWork` is `"ask"` (1.4), the bot's start-worker tool posts a question card ("Start" / "Not now"), and starts the worker only on Start.
- When it is `"now"`, the worker starts at once.
- The worker's project must be one of the bot's projects (1.1).

### 3.6 Hand-offs and reports
- A hand-off from this bot to another goes into the sender's chat as an item, kind `handoff`, with:
  - `{to, brief, state: working|done|failed|stopped, startedAt}`;
  - updated as the other bot works.
- Stop cancels the hand-off.
- The receiving bot's chat shows the brief as an item: `via: {kind: "handoff", from, brief}`.
- When the other bot reports back, the report lands in the sender's chat with `via: {kind: "report", from}`, so it shows that bot's face and name.
- Only bots hand off. The owner's `@Name` stays a mention.
- **Design:** `handoff`.

### 3.7 Checks before merging
- `bot.proof {id, botId, taskId}` answers with:
  - the PR (repo, number, title, base, head);
  - `checks` and `mergeable`, from `gh.pr`;
  - `behind`: commits behind base, for "Up to date with main";
  - `diff`;
  - `flags`:
    - `{kind: "skipped-test", text}` for each test the PR skips. Lines it adds that match `.skip(`, `xit(`, `xdescribe(`, `#[ignore]`, `t.Skip(`, `@skip` or `@pytest.mark.skip`.
    - `{kind: "outside-folders", paths}` for files outside the bot's folders (1.5).
- On failure it answers with `problem`, for "Couldn't check #809".
- Merging uses `gh.pr.merge` on the worker's worktree. The bots' guard (no merge by a bot) stays: only the owner merges.
- **Design:** `proof` (all of it: skeleton, Refresh, Merge anyway, the confirm dialog, the error).

### 3.8 Bring into the project
- This is for a worker whose branch has no PR.
- Open the PR composer in the worker's worktree after checking that it still holds the branch. The project checkout stays untouched.
- **Design:** `workerlog`.

### 3.9 Stop one worker
- `bot.worker.stop {id, botId, taskId}` cancels a delegation, unless the orchestrator already has a verb the desktop can use.
- **Design:** `system` ("Stop Sprout's worker"), `handoff` (Stop) and `workerlog` (Stop worker).

## As built

Where the code differs from the tasks above, or a desktop phase needs to know:
- **Always** is offered only on a shell command that a rule can name: not on edits or other tools, nor on a command that ends in `*`. The rest of a command a `*` rule covers may hold no `;`, `&`, `|`, `<`, `>`, `$`, backtick, parenthesis or line break.
- **A worker the owner must start** is `queued` with `queuedFor: "start"`, and its card is asked again after pocketd restarts. A bot with no projects may name any.
- **`via`** also carries `taskId`, and `bot.proof` also carries `tree`, the worktree to give `gh.pr.merge`.
- **`diff`** on a delegation is set once the worker ends on its own, not when it is stopped, and leaves out files git doesn't track.
- **`ask` items** hold permissions only, not questions, and only the Home chat's own; a worker's ask is on its delegation.
- **Stopping a worker still held for Start** counts as Not now: the bot is told. One whose chat doesn't come back from a restart is cancelled, as nothing could start it.
- **Stopping a hand-off** withdraws it, but a turn the other bot already started for it goes on.
- **Closing or replacing a bot's chat** cancels what it had under way, as before, so its hand-offs there read `stopped`.
- **`skipped-test`** reads the changes GitHub sends. It sends none for a very large file, so a skip in one isn't flagged. It lists at most 3000 files, so a bigger PR answers `problem: failed`.
- **A bot on a linked host:**
  - its `ask` and `handoff` items show here as they first were, and aren't updated in place;
  - Always is saved only when answered on its owner's computer; the host refuses it;
  - a hand-off to it has no `via` on the message in its chat;
  - the `tree` in its `bot.proof` is on the host, so `gh.pr.merge` can't merge from here.

## Checks

- Add golden files for `Delegation`'s new fields and for each new verb and item.
- `bot_allow` matching: unit tests for exact rules, trailing `*`, and a rule shared across harnesses.
- Skipped-test detection: one table test with a case per language.
- Merge: test against a temp repo with a fake `gh`, as the existing gh tests do.
