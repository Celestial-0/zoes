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
 machineName: Schema.optional(Schema.String),
 placedAuto: Schema.optional(Schema.Boolean),
 resultBranch: Schema.optional(Schema.String),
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

/** A message waiting for its session's turn to end. */
export const QueueEntry = Schema.Struct({
  id: Schema.String,
  text: Schema.String,
  origin: Schema.Literal("user", "wake", "question", "context", "handoff", "ticket"),
  state: Schema.Literal("pending", "sending", "held"),
  order: Schema.Number,
});
export type QueueEntry = typeof QueueEntry.Type;
