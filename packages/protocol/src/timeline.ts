import { MachineRequest } from "./machine-policy.js";
import { Schema } from "effect";
import { ConnectorRequestBody, DelegationRef, DeliveryBody, HandoffBody, SentFileBody } from "./orchestrator.js";
import { HostLinkBody } from "./hosts.js";
import { Recap } from "./delivery.js";

/** A session's bot: its role, the name a client shows for it, and its bot id (absent for a session saved before bots had ids). */
export const Bot = Schema.Struct({
  role: Schema.String,
  name: Schema.String,
  botId: Schema.optional(Schema.String),
});
export type Bot = typeof Bot.Type;

export const AgentStatus = Schema.Literal("needsYou", "done", "working", "idle", "closed");
export type AgentStatus = typeof AgentStatus.Type;

export const Decision = Schema.Literal("allow", "deny");
export type Decision = typeof Decision.Type;

export const DiffLine = Schema.Struct({
  number: Schema.optional(Schema.Number),
  kind: Schema.Literal("add", "del", "context"),
  text: Schema.String,
});
export type DiffLine = typeof DiffLine.Type;

export const FileDiff = Schema.Struct({
  lines: Schema.Array(DiffLine),
  additions: Schema.Number,
  deletions: Schema.Number,
  /** A write with no prior contents to compare against, so every line reads as added. */
  contentOnly: Schema.optional(Schema.Boolean),
});
export type FileDiff = typeof FileDiff.Type;

export const ToolDetail = Schema.Union(
  Schema.Struct({ kind: Schema.Literal("shell"), command: Schema.String, description: Schema.optional(Schema.String) }),
  Schema.Struct({ kind: Schema.Literal("read"), path: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("edit"), path: Schema.String, diff: Schema.optional(FileDiff) }),
  Schema.Struct({ kind: Schema.Literal("write"), path: Schema.String, diff: Schema.optional(FileDiff) }),
  Schema.Struct({ kind: Schema.Literal("search"), query: Schema.String, path: Schema.optional(Schema.String) }),
  Schema.Struct({
    kind: Schema.Literal("task"),
    description: Schema.String,
    model: Schema.optional(Schema.String),
    /** The context its sub-agent last answered from. */
    tokens: Schema.optional(Schema.Number),
    /** The workflow phase it runs in; its call sits under the Workflow call. */
    phase: Schema.optional(Schema.String),
  }),
  Schema.Struct({
    kind: Schema.Literal("other"),
    name: Schema.String,
    input: Schema.Unknown,
    /** What the call is about in words: the task a TaskStop or TaskOutput acts on. */
    description: Schema.optional(Schema.String),
  }),
);
export type ToolDetail = typeof ToolDetail.Type;

export const ToolCall = Schema.Struct({
  toolUseId: Schema.String,
  name: Schema.String,
  detail: ToolDetail,
  status: Schema.Literal("running", "ok", "error"),
  output: Schema.optional(Schema.String),
  durationMs: Schema.optional(Schema.Number),
});
export type ToolCall = typeof ToolCall.Type;

export const TaskItem = Schema.Struct({
  text: Schema.String,
  status: Schema.Literal("pending", "in_progress", "completed"),
});
export type TaskItem = typeof TaskItem.Type;

export const TurnUsage = Schema.Struct({
  inputTokens: Schema.Number,
  outputTokens: Schema.Number,
  cacheReadTokens: Schema.optional(Schema.Number),
});
export type TurnUsage = typeof TurnUsage.Type;

export const TimelineBody = Schema.Union(
  Schema.Struct({
    kind: Schema.Literal("user"),
    text: Schema.String,
    handoff: Schema.optional(Schema.Struct({
      fromProvider: Schema.String,
      toProvider: Schema.String,
      from: Schema.String,
      to: Schema.String,
      resume: Schema.optional(Schema.Boolean),
      edited: Schema.optional(Schema.Boolean),
      bytes: Schema.Number,
    })),
  }),
  Schema.Struct({ kind: Schema.Literal("assistant"), text: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("thinking"), text: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("tool"), call: ToolCall }),
  Schema.Struct({ kind: Schema.Literal("tasks"), items: Schema.Array(TaskItem) }),
  Schema.Struct({ kind: Schema.Literal("plan"), text: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("compact"), trigger: Schema.Literal("manual", "auto") }),
  Schema.Struct({
    kind: Schema.Literal("result"),
    ok: Schema.Boolean,
    durationMs: Schema.Number,
    error: Schema.optional(Schema.String),
    usage: Schema.optional(TurnUsage),
  }),
  /** Why the agent went on without a prompt, or an error it went on after. */
  Schema.Struct({
    kind: Schema.Literal("notice"),
    text: Schema.optional(Schema.String),
    error: Schema.optional(Schema.String),
    /** Set on the notice that opens a bot's Home chat on another harness; `from` and `to` are provider ids. */
    switch: Schema.optional(Schema.Struct({ from: Schema.String, to: Schema.String })),
    /** Set on the notice that stands for a new bot's hidden kickoff turn ("Bot created"). */
    created: Schema.optional(Schema.Boolean),
  }),
  DeliveryBody,
  HostLinkBody,
  ConnectorRequestBody,
  SentFileBody,
  HandoffBody,
  /** What a bot this one handed work to sent back; `via` says which. */
  Schema.Struct({ kind: Schema.Literal("report"), text: Schema.String }),
  /** A permission a bot asks its owner for, answered with permission.resolve while `answer` is absent. "gone" is one nobody answered in time. */
  Schema.Struct({
    kind: Schema.Literal("ask"),
    requestId: Schema.String,
    toolName: Schema.String,
    detail: ToolDetail,
    answer: Schema.optional(Schema.Literal("once", "always", "denied", "gone")),
    /** Its place among the asks open in the chat, when several are. */
    of: Schema.optional(Schema.Struct({ n: Schema.Number, total: Schema.Number })),
  }),
);
export type TimelineBody = typeof TimelineBody.Type;

export const TimelineItem = Schema.extend(
  TimelineBody,
  Schema.Struct({
    id: Schema.String,
    seq: Schema.Number,
    ts: Schema.Number,
    /** The tool call that spawned the sub-agent this item belongs to. */
    parentToolUseId: Schema.optional(Schema.String),
    /** Who wrote a user item pocketd sent itself. Absent on the user's own. */
    origin: Schema.optional(Schema.Union(Schema.Literal("wake", "question", "context", "handoff", "ticket"), Schema.String.pipe(Schema.pattern(/^machine-grant:/)))),
    /** The bot that handed this turn over, on an item of origin "handoff". */
    from: Schema.optional(Schema.String),
    /** What the owner's message in a bot's chat replies to: item `itemId` of session `agentId`, quoted as `snippet`. */
    replyTo: Schema.optional(Schema.Struct({ agentId: Schema.String, itemId: Schema.String, snippet: Schema.String })),
    /** The files the owner's message to a bot carries, read with bot.attachment; an image's size when its format tells it. */
    files: Schema.optional(
      Schema.Array(
        Schema.Struct({
          fileId: Schema.String,
          name: Schema.String,
          kind: Schema.Literal("image", "file"),
          width: Schema.optional(Schema.Number),
          height: Schema.optional(Schema.Number),
        }),
      ),
    ),
    /** On a bot's result item: who stopped the turn, "owner" or a bot's id. */
    stopped: Schema.optional(Schema.Struct({ by: Schema.String })),
    /** The bot (`from`, its id) whose chat this item came from: the hand-off that started a user item, or a report back. */
    via: Schema.optional(Schema.Struct({ kind: Schema.Literal("handoff", "report"), from: Schema.String, taskId: Schema.optional(Schema.String), brief: Schema.optional(Schema.String) })),
  }),
);
export type TimelineItem = typeof TimelineItem.Type;

export const Goal = Schema.Struct({
  objective: Schema.String,
  status: Schema.String,
  tokensUsed: Schema.optional(Schema.Number),
  tokenBudget: Schema.optional(Schema.Number),
});
export type Goal = typeof Goal.Type;

export const AgentSummary = Schema.Struct({
  id: Schema.String,
  terminalId: Schema.String,
  title: Schema.String,
  provisional: Schema.optional(Schema.Boolean),
  cwd: Schema.String,
  provider: Schema.String,
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  access: Schema.optional(Schema.String),
  status: AgentStatus,
  failed: Schema.optional(Schema.Boolean),
  error: Schema.optional(Schema.String),
  attached: Schema.Boolean,
  restore: Schema.optional(Schema.String),
  compacting: Schema.optional(Schema.Boolean),
  pinned: Schema.optional(Schema.Boolean),
  remoteUrl: Schema.optional(Schema.String),
  epoch: Schema.Number,
  maxSeq: Schema.Number,
  resets: Schema.optional(Schema.Number),
  providerSessionId: Schema.optional(Schema.String),
  createdAt: Schema.Number,
  updatedAt: Schema.Number,
  project: Schema.optional(Schema.String),
  worktree: Schema.optional(Schema.String),
  mainWorktree: Schema.optional(Schema.Boolean),
  projectId: Schema.optional(Schema.String),
  tree: Schema.optional(Schema.String),
  branch: Schema.optional(Schema.String),
  tokensUsed: Schema.optional(Schema.Number),
  contextWindow: Schema.optional(Schema.Number),
  origin: Schema.optional(Schema.String),
  activity: Schema.optional(Schema.String),
  account: Schema.optional(Schema.String),
  switching: Schema.optional(Schema.String),
  chatOnly: Schema.optional(Schema.Boolean),
  goal: Schema.optional(Goal),
  options: Schema.optional(Schema.Record({ key: Schema.String, value: Schema.String })),
  /** The session that delegated to this one. */
  parent: Schema.optional(Schema.String),
  relationship: Schema.optional(Schema.Literal("subagent", "fork")),
  createdBy: Schema.optional(Schema.String),
  delegation: Schema.optional(DelegationRef),
  recap: Schema.optional(Recap),
  /** The Bot the session runs as. */
  bot: Schema.optional(Bot),
});
export type AgentSummary = typeof AgentSummary.Type;
export const RESTORE = ["resumed", "interrupted", "access_lowered", "failed"] as const;
export type RestoreOutcome = (typeof RESTORE)[number];

export const PermissionOption = Schema.Struct({ id: Schema.String, label: Schema.String });
export type PermissionOption = typeof PermissionOption.Type;

/** `fromAgentId` and `fromBot` are set when a member's request shows on its chain root: `agentId` is the root's session, `fromAgentId` the member that asked. */
export const PermissionRequest = Schema.Struct({
 machine: Schema.optional(MachineRequest),
  requestId: Schema.String,
  agentId: Schema.String,
  toolName: Schema.String,
  detail: ToolDetail,
  options: Schema.optional(Schema.Array(PermissionOption)),
  feedback: Schema.optional(Schema.Boolean),
  fromAgentId: Schema.optional(Schema.String),
  fromBot: Schema.optional(Schema.String),
});
export type PermissionRequest = typeof PermissionRequest.Type;
