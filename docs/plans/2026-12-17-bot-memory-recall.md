# Bot memory: Project recall, lessons from corrections, session review

Issues #845, #846, #851.

## Data

- `bot_memory.project` (migration 047): a fact's Project id, `''` for every Project the bot works in. Kept in the
  fact's JSON, so history, Undo, tidy-up and host moves carry it.
- `bot_runs.recalled` (047): the facts a worker's preamble quoted, as JSON, written each time the preamble is.
- Draft kind `memory`: a lesson the bot suggests from the owner's correction. Body
  `{text, project?, replaces?, previous?, quote}`. While open or dismissed it is no fact, so it never reaches
  MEMORY.md or a worker. Accepting it adds a Kept fact, or edits the fact it `replaces`, as one memory change the owner
  can Undo.
- Session review: a pure function over a settled worker's timeline items, in the `agents` crate. Nothing is stored.

## Wire

- `MemoryFact.project?: string`.
- `bot.memory.set` takes `project` (a Project id of the bot, or `""` for all) as its one change.
- `remember` (MCP) takes `project: true` to scope the fact to the run's Project.
- `ActivityEntry.recalled?: {id, text, project?, source}[]` on a worker entry.
- `DraftBody.memory` / `DraftInfo.memory`: `MemoryDraft {text, project?, replaces?, previous?, quote}`.
- `suggest_memory` (MCP, Home chat only): `{text, quote, project?: bool, replaces?: string}` → `{draftId, status}`.
- `bot.memory.suggest {botId, text, quote, project?}` (client): the owner turns a review's lesson into the same draft.

## Rules

- A worker gets the bot's unscoped facts plus those scoped to its run's Project, at most 40, newest first. A worker
  with no Project gets unscoped facts only. Another bot's run never gets them.
- The notes are quoted under "Your bot's notes", below the rules and the brief: they are notes, the brief wins, and
  they grant nothing.
- A tidy-up never merges facts of different scopes.
- `suggest_memory` is refused outside Home chat, for a quote that is a one-off ("just this once", "this time"), for text
  or a quote holding a credential, and for a quote the owner's latest messages don't contain. A suggestion whose text
  matches a fact or another open or dismissed memory draft returns that one instead.
- The review reports only events it read, each with its item id. Approvals (allowed once/always) are not corrections;
  an owner message after the brief is. A missing log says so. A recommendation is shown only when a correction or a
  repeated failure backs it. Opening it writes nothing.

## Done when

The acceptance lines of #845, #846 and #851 hold, each driven by a test or the local build.
