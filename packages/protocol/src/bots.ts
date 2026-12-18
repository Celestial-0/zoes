import { PRRef, WorkDiff } from "./orchestrator.js";
import { Schema } from "effect";
import { PhoneAccess } from "./launch.js";
import { TimelineItem } from "./timeline.js";

/**
 * Generic bots, read side: `bot.list` and `group.list`, sent whole on hello and on each change, only to a
 * connection that offers this cap.
 */
export const CAP_BOTS_V2 = "bots.v2";

/** `error.code` when a bot hands work to a bot outside every group it shares. */
export const CODE_NOT_A_MEMBER = "not_a_member";
/** `error.code` when a hand-off would make the chain deeper than the limit. */
export const CODE_CHAIN_TOO_DEEP = "chain_too_deep";
/** `error.code` when a hand-off would reach a bot already in the chain. */
export const CODE_CHAIN_LOOP = "chain_loop";

/** Where a ticket a bot files lands: never filed, To do, or Queued. */
export const CodeWork = Schema.Literal("never", "todo", "queued");
export type CodeWork = typeof CodeWork.Type;

/** A change to a ticket a bot filed that can wake it. */
export const TicketWake = Schema.Literal("merged", "failed", "closed");
export type TicketWake = typeof TicketWake.Type;

/** How a bot's new work starts: right away, or after asking its owner (the default). */
export const NewWork = Schema.Literal("now", "ask");
export type NewWork = typeof NewWork.Type;

/** A reaction the owner may put on an item of a bot's chat. */
export const Reaction = Schema.Literal("👍", "❤️", "🎉", "👀", "✅", "🙏");
export type Reaction = typeof Reaction.Type;

/** The owner's marks on one item of a bot's chat: its reactions, in the order they were added, and whether it is pinned. */
export const ItemMarks = Schema.Struct({
  agentId: Schema.String,
  itemId: Schema.String,
  reactions: Schema.Array(Schema.String),
  pinned: Schema.Boolean,
});
export type ItemMarks = typeof ItemMarks.Type;

/** A bot's rule for taking hand-offs: the bot `from` hands it work `about`, and wants an answer within `answerWithinHours`. */
export const BotWake = Schema.Struct({
  from: Schema.String,
  about: Schema.String,
  answerWithinHours: Schema.Int,
  enabled: Schema.Boolean,
});
export type BotWake = typeof BotWake.Type;

/**
 * A bot: a named agent with its own soul, memory and mode. `project` is the project's path, absent for a bot of no
 * project. `access` is its mode (ask, edits, auto, full), a plain string so a mode added later never breaks a decode.
 * `terminalId` is its home chat.
 */

/** Something a bot's chat holds, from item `itemId` of Home chat `agentId`: a link has `url`, an image or file `fileId`. */
export const LibraryEntry = Schema.Struct({
  id: Schema.Number,
  kind: Schema.Literal("image", "link", "file", "pin"),
  title: Schema.String,
  url: Schema.optional(Schema.String),
  fileId: Schema.optional(Schema.String),
  at: Schema.Number,
  agentId: Schema.String,
  itemId: Schema.String,
});
export type LibraryEntry = typeof LibraryEntry.Type;

export const BotInfo = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  project: Schema.optional(Schema.String),
  template: Schema.optional(Schema.String),
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  /** The harness it runs on, a provider id; absent from a pocketd before harnesses, whose bots run on claude. */
  agent: Schema.optional(Schema.String),
  /** The harnesses its workers may run on. */
  workers: Schema.optional(Schema.Array(Schema.String)),
  access: Schema.String,
  githubIdentity: Schema.optional(Schema.String),
  paused: Schema.optional(Schema.Boolean),
  terminalId: Schema.optional(Schema.String),
  /** Its mascot, `mascot:<accessory>:<colour>` (the desktop's `ui::mascot` Look), or from an older client an emoji; absent for the default mascot. */
  avatar: Schema.optional(Schema.String),
  /** True until the turn answering the owner's first message ends. */
  firstRun: Schema.optional(Schema.Boolean),
  /** Where the bot's hidden first turn stands; absent for none. */
  kickoff: Schema.optional(Schema.Literal("starting", "running", "replied", "start_failed", "no_reply")),
  /** Why a `start_failed` or `no_reply` kickoff failed. */
  kickoffError: Schema.optional(Schema.String),
  createdAt: Schema.Number,
  /** The bot's MCP servers by name, in order; never their config or secrets. */
  connectors: Schema.optional(Schema.Array(Schema.String)),
  /** Where a ticket the bot files lands; `openAtOnce` caps its open tickets. */
  codeWork: Schema.optional(CodeWork),
  openAtOnce: Schema.optional(Schema.Int),
  /** The changes to a ticket it filed that don't wake it. */
  ticketQuiet: Schema.optional(Schema.Array(TicketWake)),
  /** The ticket wake keeps a run that found nothing out of the Home chat. */
  ticketOnlyFound: Schema.optional(Schema.Boolean),
  /** The owner lets it file tickets; off, its code work goes to its workers. */
  tickets: Schema.optional(Schema.Boolean),
  /** The bots whose hand-offs it takes. */
  botWakes: Schema.optional(Schema.Array(BotWake)),
  /** The bot said something unread; the divider goes above item `unreadItemId` of Home chat `unreadAgentId`. */
  unread: Schema.optional(Schema.Boolean),
  unreadAgentId: Schema.optional(Schema.String),
  unreadItemId: Schema.optional(Schema.String),
  /** The linked host it runs on; absent for this computer. */
  host: Schema.optional(Schema.String),
  /** Its Home chat on that host, a tagged session id (`host/agent`), while one is open. */
  homeAgentId: Schema.optional(Schema.String),
  /** "Couldn't reach <host>": its work waits until the host is back or the owner moves it here (`host: ""`). */
  hostError: Schema.optional(Schema.String),
  /** The projects it works in, by path, in order; `project` is the first, kept for older clients. */
  projects: Schema.optional(Schema.Array(Schema.String)),
  /** Pinned to the strip at the top; `pinnedAt` (unix ms) orders the strip, oldest first. */
  pinned: Schema.optional(Schema.Boolean),
  pinnedAt: Schema.optional(Schema.Number),
  /** What it is for: SOUL.md's first paragraph. Its instructions are the rest of SOUL.md, through bot.file. */
  job: Schema.optional(Schema.String),
  /** How its new work starts: "now" (Starts right away) or "ask" (Asks before starting). */
  newWork: Schema.optional(NewWork),
  /** pocketd reads its work for failures worth a next step: its bot.activity's `suggestions`. */
  reviews: Schema.optional(Schema.Boolean),
  /** The folders it keeps to, globs relative to the project such as `apps/web/**`; none is anywhere. An edit outside them is flagged before merge, never blocked. */
  folders: Schema.optional(Schema.Array(Schema.String)),
  /** The commands it runs without asking: the command text, with an optional trailing `*`. */
  allow: Schema.optional(Schema.Array(Schema.String)),
  /** Its turns and workers under way; absent for none. */
  running: Schema.optional(Schema.Number),
  /** The line saying what it waits on its owner for, such as "Wants to run make deploy"; absent when nothing. */
  needs: Schema.optional(Schema.String),
});
export type BotInfo = typeof BotInfo.Type;

/** A group of bots working together; `members` are bot ids in order, `githubIdentity` "" when it inherits. */
export const GroupInfo = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  project: Schema.optional(Schema.String),
  template: Schema.optional(Schema.String),
  githubIdentity: Schema.String,
  members: Schema.Array(Schema.String),
  createdAt: Schema.Number,
});
export type GroupInfo = typeof GroupInfo.Type;

/** `error.code` when bot.create, bot.update or draft.accept names a bot the way another bot on the host is named. */
export const CODE_BOT_EXISTS = "bot_exists";
/** `error.code` when a verb names a bot that does not exist. */
export const CODE_UNKNOWN_BOT = "unknown_bot";
/** `error.code` when a verb names a group that does not exist. */
export const CODE_UNKNOWN_GROUP = "unknown_group";
/** `error.code` when bot.file.write's `baseRevision` is not the file's revision now; `detail` is the revision now. */
export const CODE_STALE_FILE = "stale_file";
/** `error.code` when draft.accept or draft.dismiss names a draft that is accepted, dismissed, expired or gone. */
export const CODE_DRAFT_GONE = "draft_gone";
/** `error.code` when `githubIdentity: "owner"` comes without `ackOwnLogin: true`. */
export const CODE_OWN_LOGIN_NOT_ACKNOWLEDGED = "own_login_not_acknowledged";

/** A group's GitHub identity: the bots' App or the owner's own login. */
export const GroupIdentity = Schema.Literal("app", "owner");
/** A bot's GitHub identity; "" inherits its group's. */
export const BotIdentity = Schema.Literal("", "app", "owner");

/** bot.update's change: an absent field stays as it is. `allTools` puts `tools` back to every tool. */
export const BotPatch = Schema.Struct({
  name: Schema.optional(Schema.String),
  project: Schema.optional(Schema.String),
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  /** Switches its harness: its Home chat ends and the next starts there; an unnamed model or effort goes back to the default. */
  agent: Schema.optional(Schema.String),
  /** Replaces the harnesses its workers may run on; empty is its own harness only. */
  workers: Schema.optional(Schema.Array(Schema.String)),
  access: Schema.optional(PhoneAccess),
  githubIdentity: Schema.optional(BotIdentity),
  avatar: Schema.optional(Schema.String),
  paused: Schema.optional(Schema.Boolean),
  askers: Schema.optional(Schema.Array(Schema.String)),
  tools: Schema.optional(Schema.Array(Schema.String)),
  allTools: Schema.optional(Schema.Boolean),
  disallowedTools: Schema.optional(Schema.Array(Schema.String)),
  codeWork: Schema.optional(CodeWork),
  openAtOnce: Schema.optional(Schema.Int.pipe(Schema.between(1, 12))),
  ticketQuiet: Schema.optional(Schema.Array(TicketWake)),
  ticketOnlyFound: Schema.optional(Schema.Boolean),
  tickets: Schema.optional(Schema.Boolean),
  /** Replaces the whole list of hand-off rules. */
  botWakes: Schema.optional(Schema.Array(BotWake)),
  /** Moves it to a linked host by id, or back to this computer with ""; its next Home chat starts there. */
  host: Schema.optional(Schema.String),
  /** Replaces the projects it works in, by path; `project` becomes the first. */
  projects: Schema.optional(Schema.Array(Schema.String)),
  pinned: Schema.optional(Schema.Boolean),
  /** Rewrites only SOUL.md's first paragraph; "" puts back the placeholder that asks the owner. */
  job: Schema.optional(Schema.String),
  newWork: Schema.optional(NewWork),
  reviews: Schema.optional(Schema.Boolean),
  /** Replace their lists; Remove in settings sends `allow` without that rule. */
  folders: Schema.optional(Schema.Array(Schema.String)),
  allow: Schema.optional(Schema.Array(Schema.String)),
});
export type BotPatch = typeof BotPatch.Type;

/** group.update's change: `members` replaces the list in order; a bot in another group moves out of it. */
export const GroupPatch = Schema.Struct({
  name: Schema.optional(Schema.String),
  members: Schema.optional(Schema.Array(Schema.String)),
  githubIdentity: Schema.optional(GroupIdentity),
});
export type GroupPatch = typeof GroupPatch.Type;

/** A skill a bot proposed: its folder name under `skills/` and its SKILL.md. */
export const SkillDraft = Schema.Struct({ name: Schema.String, body: Schema.String });
export type SkillDraft = typeof SkillDraft.Type;

/** A bot a bot proposed; `connectors` are server names only, never secrets. */
export const BotDraft = Schema.Struct({
  name: Schema.String,
  soul: Schema.String,
  skills: Schema.Array(SkillDraft),
  connectors: Schema.Array(Schema.String),
});
export type BotDraft = typeof BotDraft.Type;

/**
 * A lesson a bot suggests from the owner's correction: `text` as the fact would read, for `project` (absent: every
 * Project), from the owner's words `quote`. `replaces` is the fact it would change and `previous` that fact's text.
 */
export const MemoryDraft = Schema.Struct({
  text: Schema.String,
  project: Schema.optional(Schema.String),
  replaces: Schema.optional(Schema.String),
  previous: Schema.optional(Schema.String),
  quote: Schema.String,
});
export type MemoryDraft = typeof MemoryDraft.Type;

/** A draft's content, exactly one of `bot`, `skill`, `memory`; draft.accept's `edits` replace it whole. */
export const DraftBody = Schema.Struct({
  bot: Schema.optional(BotDraft),
  skill: Schema.optional(SkillDraft),
  memory: Schema.optional(MemoryDraft),
});
export type DraftBody = typeof DraftBody.Type;

/** What draft.accept made; absent while the draft is open. */
export const DraftResult = Schema.Struct({ botIds: Schema.Array(Schema.String) });
export type DraftResult = typeof DraftResult.Type;

/**
 * A draft as the owner sees it. `kind` (bot, skill, memory) and `status` (open, accepted, dismissed, expired) are plain
 * strings so a later one never breaks a decode. `result` is what accept made: the new bot's id (for a skill, the bot
 * that got it).
 */
export const DraftInfo = Schema.Struct({
  id: Schema.String,
  kind: Schema.String,
  proposerBotId: Schema.String,
  status: Schema.String,
  why: Schema.optional(Schema.String),
  bot: Schema.optional(BotDraft),
  skill: Schema.optional(SkillDraft),
  memory: Schema.optional(MemoryDraft),
  result: Schema.optional(DraftResult),
  createdAt: Schema.Number,
  expiresAt: Schema.Number,
});
export type DraftInfo = typeof DraftInfo.Type;

/** A skill in a bot's `skills/`; `approved` is false for one never approved or changed since. */
export const SkillInfo = Schema.Struct({ name: Schema.String, sha: Schema.String, approved: Schema.Boolean });
export type SkillInfo = typeof SkillInfo.Type;

/** A member a template creates: its key, the bot's name and model, and the names of the skills it comes with. */
export const TemplateMemberInfo = Schema.Struct({
  key: Schema.String,
  name: Schema.String,
  model: Schema.optional(Schema.String),
  skills: Schema.Array(Schema.String),
});
export type TemplateMemberInfo = typeof TemplateMemberInfo.Type;

/**
 * A template as the gallery shows it; `source` is builtin or user, `connectors` the MCP servers its members come with (by name), `automations` how many automations it defines.
 */
export const TemplateInfo = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  source: Schema.String,
  description: Schema.optional(Schema.String),
  githubIdentity: Schema.String,
  members: Schema.Array(TemplateMemberInfo),
  connectors: Schema.Array(Schema.String),
  automations: Schema.Number,
});
export type TemplateInfo = typeof TemplateInfo.Type;

/** A memory fact's state: New until the owner keeps or archives it; the bot reads New and Kept facts. */
export const FactState = Schema.Literal("new", "kept", "archived");
export type FactState = typeof FactState.Type;

/**
 * One fact of a bot's memory, a line of its MEMORY.md unless archived. `source.kind` is chat, run, ticket, bot (another
 * bot) or owner; `source.label` names it ("home chat", "run Dec 1 9:00"). `project` is the project id it holds in;
 * absent for every Project the bot works in.
 */
export const MemoryFact = Schema.Struct({
  id: Schema.String,
  text: Schema.String,
  state: FactState,
  source: Schema.Struct({ kind: Schema.String, label: Schema.String }),
  createdAt: Schema.Number,
  changedAt: Schema.Number,
  project: Schema.optional(Schema.String),
});
export type MemoryFact = typeof MemoryFact.Type;

/** Lines of a memory a tidy-up made one: the texts it took in and the text it made. */
export const MemoryMerge = Schema.Struct({
  from: Schema.Array(Schema.String),
  into: Schema.String,
});
export type MemoryMerge = typeof MemoryMerge.Type;

/**
 * One change to a fact: `change` is added, kept, archived, edited or forgotten, `actor` bot or owner, `text` the fact
 * after it (before it, for a forget). `undoable` is true for the latest change to its fact.
 * The nightly tidy-up is one entry: `change` tidied, `actor` tidy, an empty `factId`, `text` what it did ("Tidied 12
 * lines: 3 merged, 9 moved to archive"), `merged` and `archived` which lines. `undoable` is true while each of them
 * is still the latest change to its fact, and Undo takes all of it back.
 */
export const MemoryEntry = Schema.Struct({
  id: Schema.String,
  factId: Schema.String,
  change: Schema.String,
  actor: Schema.String,
  text: Schema.String,
  at: Schema.Number,
  undoable: Schema.Boolean,
  merged: Schema.optional(Schema.Array(MemoryMerge)),
  archived: Schema.optional(Schema.Array(Schema.String)),
});
export type MemoryEntry = typeof MemoryEntry.Type;

/** A fact a worker's preamble quoted: its id, text, Project and where it came from. */
export const Recalled = Schema.Struct({
  id: Schema.String,
  text: Schema.String,
  project: Schema.optional(Schema.String),
  source: Schema.Struct({ kind: Schema.String, label: Schema.String }),
});
export type Recalled = typeof Recalled.Type;

/** What a bot's activity entry is: a ticket it filed, a run its wakes started, a job it handed on, or a change to its memory. */
export const ActivityKind = Schema.Literal("ticket", "run", "handoff", "memory", "worker");
export type ActivityKind = typeof ActivityKind.Type;

/**
 * One line of a bot's activity. `id` is "<kind>:<source id>", stable across reads; `at` is when it last changed (unix
 * ms); `title` is the line as pocketd words it. `state` is a ticket's Board state (todo, queued, live, closed, with
 * `status` and `closedWhy` as the Board has them), a run's (working, done, quiet, failed), a hand-off's (sent, answered,
 * noanswer) or a memory change (added, kept, archived, edited, forgotten, tidied). A run says what woke it in `trigger`
 * (schedule, webhook, manual, ticket), the wake to run again in `automationId`, its session in `agentId`, and when it
 * ended in `endedAt`. `undo` is the memory history entry bot.memory.undo takes, while the change can be undone.
 */
export const ActivityEntry = Schema.Struct({
  id: Schema.String,
  kind: ActivityKind,
  at: Schema.Number,
  title: Schema.String,
  state: Schema.String,
  detail: Schema.optional(Schema.String),
  ticketId: Schema.optional(Schema.String),
  number: Schema.optional(Schema.Number),
  status: Schema.optional(Schema.String),
  closedWhy: Schema.optional(Schema.String),
  trigger: Schema.optional(Schema.String),
  automationId: Schema.optional(Schema.String),
  agentId: Schema.optional(Schema.String),
  endedAt: Schema.optional(Schema.Number),
  undo: Schema.optional(Schema.String),
  /** Set on a work item: a run, a hand-off or a worker. */
  bucket: Schema.optional(Schema.Literal("now", "next", "done")),
  /** A worker's pull request. */
  pr: Schema.optional(PRRef),
  /** The facts of its bot a worker's preamble quoted. */
  recalled: Schema.optional(Schema.Array(Recalled)),
});
export type ActivityEntry = typeof ActivityEntry.Type;

/**
 * A next step a review of a bot's work found: a failure nobody has taken up. `id` names its evidence ("worker:<task>",
 * "run:<run>", "ticket:<ticket>/<session>"), so new evidence is a new suggestion; bot.suggestion.dismiss takes it. `at`
 * is when it failed. `why` says what failed; `agentId` is the session it failed in, `taskId` the worker whose log shows
 * it, `ticketId` its ticket.
 */
export const Suggestion = Schema.Struct({
  id: Schema.String,
  at: Schema.Number,
  title: Schema.String,
  why: Schema.optional(Schema.String),
  agentId: Schema.optional(Schema.String),
  taskId: Schema.optional(Schema.String),
  ticketId: Schema.optional(Schema.String),
});
export type Suggestion = typeof Suggestion.Type;

/** `error.code` when bot.memory.set names a fact that is gone. */
export const CODE_UNKNOWN_FACT = "unknown_fact";
/** `error.code` when bot.memory.undo names a change that is gone. */
export const CODE_UNKNOWN_MEMORY_ENTRY = "unknown_memory_entry";
/** `error.code` when bot.memory.undo names a change that isn't the latest to its fact. */
export const CODE_NOT_UNDOABLE = "not_undoable";
/** `error.code` when bot.ticket.hand names a paused bot; a ticket that is gone or started is `unknown_ticket` or `ticket_busy`. */
export const CODE_BOT_PAUSED = "bot_paused";

const BotRef = { id: Schema.String, botId: Schema.String };
const GroupRef = { id: Schema.String, groupId: Schema.String };

/** The bots.v2 client verbs (Phase 1); pocketd takes them only from the owner. */
export const BotClient = [
  Schema.Struct({
    type: Schema.Literal("bot.create"),
    id: Schema.String,
    name: Schema.String,
    hostId: Schema.optional(Schema.String),
    project: Schema.optional(Schema.String),
    template: Schema.optional(Schema.String),
    job: Schema.optional(Schema.String),
    avatar: Schema.optional(Schema.String),
    githubIdentity: Schema.optional(BotIdentity),
    ackOwnLogin: Schema.optional(Schema.Boolean),
    /** The automation the bot is made from: it becomes the bot's wake. */
    automationId: Schema.optional(Schema.String),
    /** The harness it runs on, a provider id (Claude Code when absent), and those its workers may run on. */
    agent: Schema.optional(Schema.String),
    workers: Schema.optional(Schema.Array(Schema.String)),
    /** The projects it works in, by path, in order; `project` is ignored when this is set. */
    projects: Schema.optional(Schema.Array(Schema.String)),
  }),
  Schema.Struct({ type: Schema.Literal("bot.update"), ...BotRef, patch: BotPatch, ackOwnLogin: Schema.optional(Schema.Boolean) }),
  Schema.Struct({ type: Schema.Literal("bot.delete"), ...BotRef }),
  Schema.Struct({ type: Schema.Literal("bot.open"), ...BotRef }),
  Schema.Struct({ type: Schema.Literal("bot.kickoff.retry"), ...BotRef }),
  Schema.Struct({ type: Schema.Literal("bot.file.read"), ...BotRef, path: Schema.String }),
  Schema.Struct({ type: Schema.Literal("bot.file.write"), ...BotRef, path: Schema.String, content: Schema.String, baseRevision: Schema.String }),
  Schema.Struct({ type: Schema.Literal("bot.skill.approve"), ...BotRef, name: Schema.String, sha: Schema.String }),
  Schema.Struct({ type: Schema.Literal("bot.skill.reject"), ...BotRef, name: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("bot.connector.set"),
    ...BotRef,
    name: Schema.String,
    config: Schema.Record({ key: Schema.String, value: Schema.Unknown }),
    secrets: Schema.optional(Schema.Record({ key: Schema.String, value: Schema.String })),
  }),
  Schema.Struct({ type: Schema.Literal("bot.connector.delete"), ...BotRef, name: Schema.String }),
  /** Asks for a bot's memory; pocketd answers with bot.memory and sends it again after each change. */
  Schema.Struct({ type: Schema.Literal("bot.memory"), ...BotRef }),
  /** The owner's change to a fact: exactly one of `state`, `text`, `project` (a Project of the bot, "" for all) or `forget: true`. */
  Schema.Struct({
    type: Schema.Literal("bot.memory.set"),
    ...BotRef,
    factId: Schema.String,
    state: Schema.optional(Schema.Literal("kept", "archived")),
    text: Schema.optional(Schema.String),
    project: Schema.optional(Schema.String),
    forget: Schema.optional(Schema.Literal(true)),
  }),
  /** The owner turns a lesson (from a session review) into a suggested lesson they then accept or dismiss like the bot's. */
  Schema.Struct({
    type: Schema.Literal("bot.memory.suggest"),
    ...BotRef,
    text: Schema.String,
    quote: Schema.String,
    project: Schema.optional(Schema.String),
  }),
  Schema.Struct({
    type: Schema.Literal("bot.memory.set"),
    ...BotRef,
    previousNotes: Schema.Array(Schema.String),
    notes: Schema.Array(Schema.String),
  }),
  /** Takes back a change, which must be the latest to its fact. */
  Schema.Struct({ type: Schema.Literal("bot.memory.undo"), ...BotRef, entryId: Schema.String }),
  /** Asks for a bot's activity; pocketd answers with bot.activity and sends it again after each change. */
  Schema.Struct({ type: Schema.Literal("bot.activity"), ...BotRef }),
  /** Hides a suggestion; its id names its evidence, so new evidence comes as a new one. */
  Schema.Struct({ type: Schema.Literal("bot.suggestion.dismiss"), ...BotRef, suggestionId: Schema.String }),
  /** A page of a bot's chat across its Home chats: the newest, or with `agentId` and `beforeSeq` the one before that item. */
  Schema.Struct({
    type: Schema.Literal("bot.timeline"),
    ...BotRef,
    agentId: Schema.optional(Schema.String),
    beforeSeq: Schema.optional(Schema.Number),
    limit: Schema.optional(Schema.Number),
  }),
  /** Reads a file a `file` card names. */
  Schema.Struct({ type: Schema.Literal("bot.attachment"), ...BotRef, fileId: Schema.String }),
  /** Toggles the owner's reaction on an item of one of the bot's Home chats. */
  Schema.Struct({ type: Schema.Literal("bot.react"), ...BotRef, agentId: Schema.String, itemId: Schema.String, emoji: Reaction }),
  Schema.Struct({ type: Schema.Literal("bot.pin"), ...BotRef, agentId: Schema.String, itemId: Schema.String, pinned: Schema.Boolean }),
  /** A page of the bot's Library; `before` is the `id` of the last entry of the page before it, in either order. */
  Schema.Struct({
    type: Schema.Literal("bot.library"),
    ...BotRef,
    filter: Schema.Literal("all", "images", "links", "files"),
    order: Schema.Literal("newest", "oldest"),
    query: Schema.optional(Schema.String),
    before: Schema.optional(Schema.Number),
  }),
  /** A file for the bot, up to 20 MB, in chunks of at most 512 KB (`data` is base64) under an id the client picks. Each
   * chunk is acked, the last answered with bot.attachment.done; agent.prompt then names it in `files`. */
  Schema.Struct({
    type: Schema.Literal("bot.attachment.put"),
    ...BotRef,
    fileId: Schema.String,
    name: Schema.String,
    index: Schema.Number,
    data: Schema.String,
    last: Schema.Boolean,
  }),
  /** Stops the bot's turns and workers and cancels its queued workers; bots.stop does so for every bot. Both are answered with bots.stopped. */
  Schema.Struct({ type: Schema.Literal("bot.stop"), ...BotRef }),
  Schema.Struct({ type: Schema.Literal("bots.stop"), id: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("bot.thread"),
    ...BotRef,
    agentId: Schema.String,
    taskId: Schema.String,
    title: Schema.String,
    text: Schema.String,
    project: Schema.optional(Schema.String),
  }),
  /** Cancels one of the bot's workers or hand-offs, running or queued. */
  Schema.Struct({ type: Schema.Literal("bot.worker.stop"), ...BotRef, taskId: Schema.String }),
  /** Asks what to check before merging the PR of one of the bot's workers. */
  Schema.Struct({ type: Schema.Literal("bot.proof"), ...BotRef, taskId: Schema.String }),
  /** The owner closes a goal of their bot, whether or not its criteria hold. */
  Schema.Struct({ type: Schema.Literal("bot.goal.close"), ...BotRef, goalId: Schema.String }),
  /** The owner read the bot's chat up to item `seq` of Home chat `agentId`; a mark already past it stays. With `unread`
   * (Mark as unread), the mark moves back to just before the bot's latest message instead. */
  Schema.Struct({ type: Schema.Literal("bot.read"), ...BotRef, agentId: Schema.String, seq: Schema.Number, unread: Schema.optional(Schema.Literal(true)) }),
  /** Hands a To do or Queued ticket to a bot, which is told in its Home chat and may start it. */
  Schema.Struct({ type: Schema.Literal("bot.ticket.hand"), ...BotRef, ticketId: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("group.create"),
    id: Schema.String,
    name: Schema.String,
    template: Schema.optional(Schema.String),
    omit: Schema.optional(Schema.Array(Schema.String)),
    project: Schema.optional(Schema.String),
    members: Schema.optional(Schema.Array(Schema.String)),
    githubIdentity: GroupIdentity,
    ackOwnLogin: Schema.optional(Schema.Boolean),
  }),
  Schema.Struct({ type: Schema.Literal("group.update"), ...GroupRef, patch: GroupPatch, ackOwnLogin: Schema.optional(Schema.Boolean) }),
  Schema.Struct({ type: Schema.Literal("group.delete"), ...GroupRef }),
  /** Puts a bot in a group, or in none without `groupId`. */
  Schema.Struct({ type: Schema.Literal("group.move"), id: Schema.String, botId: Schema.String, groupId: Schema.optional(Schema.String) }),
  Schema.Struct({ type: Schema.Literal("draft.accept"), id: Schema.String, draftId: Schema.String, edits: Schema.optional(DraftBody) }),
  Schema.Struct({ type: Schema.Literal("draft.dismiss"), id: Schema.String, draftId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("template.list"), id: Schema.String }),
  Schema.Struct({ type: Schema.Literal("template.save"), ...GroupRef, name: Schema.String }),
  Schema.Struct({ type: Schema.Literal("template.delete"), id: Schema.String, templateId: Schema.String }),
] as const;

export const BotServer = [
  Schema.Struct({ type: Schema.Literal("bot.list"), bots: Schema.Array(BotInfo) }),
  Schema.Struct({ type: Schema.Literal("group.list"), groups: Schema.Array(GroupInfo) }),
  /** The answer to bot.file.read and to a bot.file.write that landed; `revision` "" = the file does not exist. */
  Schema.Struct({
    type: Schema.Literal("bot.file"),
    id: Schema.optional(Schema.String),
    botId: Schema.String,
    path: Schema.String,
    content: Schema.String,
    revision: Schema.String,
  }),
  /** One bot's skills, pushed on hello and on each change. */
  Schema.Struct({ type: Schema.Literal("bot.skills"), botId: Schema.String, skills: Schema.Array(SkillInfo) }),
  Schema.Struct({ type: Schema.Literal("draft.list"), drafts: Schema.Array(DraftInfo) }),
  /** A bot's facts and its latest changes (at most 200), newest first: the answer to bot.memory (with its `id`), and a push after a change (without). */
  Schema.Struct({
    type: Schema.Literal("bot.memory"),
    id: Schema.optional(Schema.String),
    botId: Schema.String,
    facts: Schema.Array(MemoryFact),
    history: Schema.Array(MemoryEntry),
  }),
  /** A bot's activity (at most 200 entries) and its suggestions, newest first: the answer to bot.activity (with its `id`), and a push after a change (without). */
  Schema.Struct({
    type: Schema.Literal("bot.activity"),
    id: Schema.optional(Schema.String),
    botId: Schema.String,
    entries: Schema.Array(ActivityEntry),
    suggestions: Schema.optional(Schema.Array(Suggestion)),
  }),
  /** The answer to bot.attachment; `data` is base64. */
  Schema.Struct({ type: Schema.Literal("bot.attachment"), id: Schema.String, botId: Schema.String, fileId: Schema.String, name: Schema.String, data: Schema.String }),
  Schema.Struct({ type: Schema.Literal("bot.attachment.done"), id: Schema.String, botId: Schema.String, fileId: Schema.String }),
  /** The answer to bot.library. Pins come under the filter "all" only. */
  Schema.Struct({ type: Schema.Literal("bot.library"), id: Schema.String, botId: Schema.String, entries: Schema.Array(LibraryEntry), hasMore: Schema.Boolean }),
  /** The answer to bot.stop and bots.stop: the turns and workers stopped, and the queued workers cancelled. */
  Schema.Struct({ type: Schema.Literal("bots.stopped"), id: Schema.String, turns: Schema.Number, workers: Schema.Number, queued: Schema.Number }),
  /** The answer to bot.proof; `tree` is where gh.pr.merge merges it. With a `problem` only `pr` is known, if that. */
  Schema.Struct({
    type: Schema.Literal("bot.proof"),
    commit: Schema.optional(Schema.String),
    revision: Schema.optional(Schema.String),
    gate: Schema.optional(Schema.String),
    merged: Schema.optional(Schema.Boolean),
    patches: Schema.optional(
      Schema.Array(
        Schema.Struct({
          filename: Schema.String,
          previous_filename: Schema.optional(Schema.String),
          status: Schema.optional(Schema.String),
          patch: Schema.optional(Schema.String),
          additions: Schema.Number,
          deletions: Schema.Number,
        }),
      ),
    ),
    id: Schema.String,
    botId: Schema.String,
    taskId: Schema.String,
    tree: Schema.optional(Schema.String),
    problem: Schema.optional(Schema.Literal("missing", "signedOut", "noRemote", "noPR", "failed")),
    pr: Schema.optional(
      Schema.Struct({
        repo: Schema.String,
        number: Schema.Number,
        title: Schema.String,
        url: Schema.String,
        base: Schema.String,
        head: Schema.String,
      }),
    ),
    checks: Schema.optional(Schema.Struct({ passed: Schema.Number, failed: Schema.Number, pending: Schema.Number })),
    mergeable: Schema.optional(Schema.String),
    /** Commits its base has and it hasn't. */
    behind: Schema.Number,
    diff: Schema.optional(WorkDiff),
    flags: Schema.Array(
      Schema.Union(
        Schema.Struct({ kind: Schema.Literal("skipped-test"), text: Schema.String }),
        Schema.Struct({ kind: Schema.Literal("outside-folders"), paths: Schema.Array(Schema.String) }),
      ),
    ),
  }),
  /** Tells the owner what pocketd did for a bot beside the answer they gave, as saving a command it may run. */
  Schema.Struct({ type: Schema.Literal("bot.notice"), botId: Schema.String, text: Schema.String }),
  /** The answer to bot.timeline: the bot's Home chats oldest first; item ids and seqs are each chat's own. */
  Schema.Struct({
    type: Schema.Literal("bot.timeline"),
    id: Schema.String,
    botId: Schema.String,
    chats: Schema.Array(Schema.Struct({ agentId: Schema.String, startedAt: Schema.Number, items: Schema.Array(TimelineItem) })),
    hasOlder: Schema.Boolean,
  }),
  /** Every mark on a bot's chat, one entry per item; sent on bot.open and after each change. */
  Schema.Struct({ type: Schema.Literal("bot.marks"), botId: Schema.String, marks: Schema.Array(ItemMarks) }),
  /** The answer to template.list (with its `id`), and a push after a change (without). */
  Schema.Struct({ type: Schema.Literal("template.list"), id: Schema.optional(Schema.String), templates: Schema.Array(TemplateInfo) }),
] as const;
