import { Schema } from "effect";

export const CAP_ORCHESTRATOR = "orchestrator.v1";

/** A child session's delegation, on its AgentSummary. */
export const DelegationRef = Schema.Struct({
  taskId: Schema.String,
  status: Schema.String,
  workState: Schema.optional(Schema.String),
});
export type DelegationRef = typeof DelegationRef.Type;

export const DelegationStatus = Schema.Literal("queued", "starting", "working", "completed", "failed", "cancelled");

/** One session a chat delegated to, as its panel shows it. */
export const PRRef = Schema.Struct({
  /** owner/name */
  repo: Schema.String,
  number: Schema.Number,
});
export type PRRef = typeof PRRef.Type;

/** An entry of a worker's task list, or a tool it ran when it keeps none. */
export const WorkStep = Schema.Struct({
  text: Schema.String,
  state: Schema.Literal("done", "cur", "todo", "fail"),
});
export type WorkStep = typeof WorkStep.Type;

export const WorkDiff = Schema.Struct({ additions: Schema.Number, deletions: Schema.Number, files: Schema.Number });
export type WorkDiff = typeof WorkDiff.Type;

/** A criterion of a bot goal with its latest result; `previous` is the one before it, as a retry's before and after. */
export const BotGoalCriterion = Schema.Struct({
  text: Schema.String,
  verify: Schema.optional(Schema.Boolean),
  status: Schema.Literal("unchecked", "passed", "failed", "unverified"),
  previous: Schema.optional(Schema.Literal("passed", "failed", "unverified")),
  stale: Schema.optional(Schema.Boolean),
  claim: Schema.optional(Schema.Boolean),
  how: Schema.optional(Schema.String),
  evidence: Schema.optional(Schema.String),
  revision: Schema.optional(Schema.String),
  reason: Schema.optional(Schema.String),
  next: Schema.optional(Schema.String),
});

/** One request an owner made of a bot, followed across its workers and hand-offs. */
export const BotGoal = Schema.Struct({
  id: Schema.String,
  text: Schema.String,
  owner: Schema.optional(Schema.String),
  state: Schema.Literal("open", "done", "closed"),
  blocker: Schema.optional(Schema.String),
  needsYou: Schema.optional(Schema.String),
  next: Schema.optional(Schema.String),
  retries: Schema.optional(Schema.Number),
  attempts: Schema.optional(Schema.Number),
  criteria: Schema.optional(Schema.Array(BotGoalCriterion)),
});
export type BotGoal = typeof BotGoal.Type;

export const Delegation = Schema.Struct({
  taskId: Schema.String,
  parentId: Schema.String,
  childId: Schema.optional(Schema.String),
  title: Schema.String,
  agent: Schema.String,
  model: Schema.optional(Schema.String),
  status: DelegationStatus,
  summary: Schema.optional(Schema.String),
  error: Schema.optional(Schema.String),
  question: Schema.optional(Schema.String),
  createdAt: Schema.Number,
  settledAt: Schema.optional(Schema.Number),
  /** The host a task runs on; its `childId` then carries that host's tag, `<hostId>/<theirId>`. */
  environmentId: Schema.optional(Schema.String),
  /** The pull request a worker had opened when its task completed. */
  pr: Schema.optional(PRRef),
  /** The worker's latest steps, at most 5, oldest first. `earlier` came before them; of `total`, those left after them are still to do. */
  steps: Schema.optional(Schema.Array(WorkStep)),
  earlier: Schema.optional(Schema.Number),
  total: Schema.optional(Schema.Number),
  branch: Schema.optional(Schema.String),
  /** What the worker changed on its branch, once its task settled. */
  diff: Schema.optional(WorkDiff),
  /** Why a queued task waits: for a free slot, or for the owner to say Start. */
  queuedFor: Schema.optional(Schema.Literal("slot", "start")),
  /** The permission the worker waits on, answered with permission.resolve. */
  ask: Schema.optional(Schema.Struct({ requestId: Schema.String, agentId: Schema.String, command: Schema.String })),
 machineName: Schema.optional(Schema.String),
 placedAuto: Schema.optional(Schema.Boolean),
 resultBranch: Schema.optional(Schema.String),
  /** The request the task works toward, shared by every task of it. */
  goal: Schema.optional(BotGoal),
});
export type Delegation = typeof Delegation.Type;

/** A timeline item: what pocketd told the parent about its children. */
export const DeliveryBody = Schema.Struct({
  kind: Schema.Literal("delivery"),
  taskIds: Schema.Array(Schema.String),
  childIds: Schema.Array(Schema.String),
  titles: Schema.Array(Schema.String),
  agents: Schema.Array(Schema.String),
  outcome: Schema.Literal("done", "failed", "asks"),
  question: Schema.optional(Schema.String),
  /** The tasks above that opened a pull request. */
  prs: Schema.optional(Schema.Array(Schema.Struct({ taskId: Schema.String, repo: Schema.String, number: Schema.Number }))),
});

/** A timeline item: a card where a bot asks its owner for a connector, added with bot.connector.set. */
export const ConnectorRequestBody = Schema.Struct({
  kind: Schema.Literal("connector_request"),
  name: Schema.String,
  reason: Schema.String,
});

/** A timeline item: a file a bot sent its owner, read with bot.attachment. */
export const SentFileBody = Schema.Struct({
  kind: Schema.Literal("file"),
  botId: Schema.String,
  fileId: Schema.String,
  name: Schema.String,
  size: Schema.Number,
});

/** A timeline item: work a bot handed to bot `to`, stopped with bot.worker.stop. */
export const HandoffBody = Schema.Struct({
  kind: Schema.Literal("handoff"),
  taskId: Schema.String,
  to: Schema.String,
  brief: Schema.String,
  state: Schema.Literal("working", "done", "failed", "stopped"),
  startedAt: Schema.Number,
});

/** A message waiting for its session's turn to end. */
export const QueueEntry = Schema.Struct({
  id: Schema.String,
  text: Schema.String,
  origin: Schema.Literal("user", "wake", "question", "context", "handoff", "ticket"),
  state: Schema.Literal("pending", "sending", "held"),
  order: Schema.Number,
});
export type QueueEntry = typeof QueueEntry.Type;
