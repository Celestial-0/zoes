import { Schema } from "effect";
import { Access, ProviderId } from "./launch.js";

export const Schedule = Schema.Union(
  Schema.Struct({ kind: Schema.Literal("days"), days: Schema.Array(Schema.Int), time: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("interval"), everyMin: Schema.Int }),
  Schema.Struct({ kind: Schema.Literal("webhook") }),
);
export type Schedule = typeof Schedule.Type;

export const AutomationDraft = Schema.Struct({
  id: Schema.optional(Schema.String),
  name: Schema.String,
  prompt: Schema.String,
  provider: ProviderId,
  folder: Schema.String,
  schedule: Schedule,
  /** The IANA zone a days schedule's clock time is in; absent is the host's. */
  timeZone: Schema.optional(Schema.String),
  /** On a bot's wake: where its run reports, and whether a run that found nothing stays out of the chat. */
  resultsTo: Schema.optional(Schema.Literal("new", "home")),
  onlyWhenFound: Schema.optional(Schema.Boolean),
  enabled: Schema.Boolean,
  access: Schema.optional(Access),
  newWorktree: Schema.optional(Schema.Boolean),
  base: Schema.optional(Schema.String),
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  /** On a new automation, the bot it is a wake of; an edit keeps the bot it has. */
  botId: Schema.optional(Schema.String),
});

export const Automation = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  prompt: Schema.String,
  provider: ProviderId,
  folder: Schema.String,
  schedule: Schedule,
  /** The IANA zone a days schedule's clock time is in; absent is the host's. */
  timeZone: Schema.optional(Schema.String),
  /** On a bot's wake: where its run reports, and whether a run that found nothing stays out of the chat. */
  resultsTo: Schema.optional(Schema.Literal("new", "home")),
  onlyWhenFound: Schema.optional(Schema.Boolean),
  enabled: Schema.Boolean,
  access: Schema.optional(Access),
  newWorktree: Schema.optional(Schema.Boolean),
  base: Schema.optional(Schema.String),
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  nextRunAt: Schema.optional(Schema.Number),
  createdBy: Schema.optional(Schema.String),
  bound: Schema.optional(Schema.String),
  webhook: Schema.optional(Schema.Boolean),
  webhookUrl: Schema.optional(Schema.String),
  botId: Schema.optional(Schema.String),
  createdByBot: Schema.optional(Schema.String),
  enabledBy: Schema.optional(Schema.String),
  enabledAt: Schema.optional(Schema.Number),
});
export type Automation = typeof Automation.Type;

export const RunStatus = Schema.Literal("pending", "running", "waiting", "succeeded", "failed", "skipped", "cancelled", "held");

export const Run = Schema.Struct({
  id: Schema.String,
  automationId: Schema.String,
  status: RunStatus,
  trigger: Schema.Literal("schedule", "manual"),
  why: Schema.optional(Schema.String),
  summary: Schema.optional(Schema.String),
  startedAt: Schema.Number,
  finishedAt: Schema.optional(Schema.Number),
  agentId: Schema.optional(Schema.String),
  terminalId: Schema.optional(Schema.String),
  access: Schema.optional(Schema.String),
  worktree: Schema.optional(Schema.String),
  /** Ended having found nothing; `summary` says why. */
  quiet: Schema.optional(Schema.Boolean),
});
export type Run = typeof Run.Type;
