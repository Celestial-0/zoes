import { Schema } from "effect";
import { Delegation, WorkStep } from "./orchestrator.js";

/** A bot's task inbox: bot.tasks.list, bot.task.detail, bot.task.activity, bot.task.comments, bot.task.comment and the bot.tasks.changed push. */
export const CAP_BOT_TASKS = "bot.tasks.v1";

/** The inbox groups, in the order a client shows them. */
export const TaskGroup = Schema.Literal("needs", "working", "todo", "done", "failed", "stopped");
export type TaskGroup = typeof TaskGroup.Type;

export const TaskCounts = Schema.Struct({
  needs: Schema.Number,
  working: Schema.Number,
  todo: Schema.Number,
  done: Schema.Number,
  failed: Schema.Number,
  stopped: Schema.Number,
});
export type TaskCounts = typeof TaskCounts.Type;

/** `preview` is what the row says under the title; `updatedAt` is when the task settled. */
export const TaskRow = Schema.Struct({
  taskId: Schema.String,
  title: Schema.String,
  group: TaskGroup,
  createdAt: Schema.Number,
  preview: Schema.String,
  updatedAt: Schema.optional(Schema.Number),
  agent: Schema.optional(Schema.String),
  branch: Schema.optional(Schema.String),
});
export type TaskRow = typeof TaskRow.Type;

/** One thing in a task's activity; `time` is unix ms, `requestId` a question's or permission's. */
export const TaskEvent = Schema.Struct({
  id: Schema.String,
  time: Schema.Number,
  kind: Schema.Literal("created", "queued", "started", "step", "tool", "question", "permission", "answer", "comment", "done", "failed", "stopped"),
  title: Schema.String,
  text: Schema.optional(Schema.String),
  file: Schema.optional(Schema.String),
  result: Schema.optional(Schema.String),
  requestId: Schema.optional(Schema.String),
});
export type TaskEvent = typeof TaskEvent.Type;

/** `authorId` is "owner" for the owner and the bot's id for the bot. */
export const TaskComment = Schema.Struct({
  id: Schema.String,
  authorKind: Schema.Literal("owner", "bot"),
  authorId: Schema.String,
  text: Schema.String,
  createdAt: Schema.Number,
});
export type TaskComment = typeof TaskComment.Type;

const TaskRef = { id: Schema.String, botId: Schema.String, taskId: Schema.String };
const Page = { cursor: Schema.optional(Schema.String), limit: Schema.optional(Schema.Number) };

export const BotTasksClient = [
  /** A page of the bot's tasks, all or one group's; `countOnly` reads just the counts. Watching ends on unwatch or a list naming another bot. */
  Schema.Struct({
    type: Schema.Literal("bot.tasks.list"),
    id: Schema.String,
    botId: Schema.String,
    group: Schema.optional(TaskGroup),
    countOnly: Schema.optional(Schema.Boolean),
    unwatch: Schema.optional(Schema.Boolean),
    ...Page,
  }),
  Schema.Struct({ type: Schema.Literal("bot.task.detail"), ...TaskRef }),
  Schema.Struct({ type: Schema.Literal("bot.task.activity"), ...TaskRef, ...Page }),
  Schema.Struct({ type: Schema.Literal("bot.task.comments"), ...TaskRef, ...Page }),
  /** The owner's comment; sent again with the same `commentId` and text, pocketd answers with the one it saved. */
  Schema.Struct({ type: Schema.Literal("bot.task.comment"), ...TaskRef, commentId: Schema.String, text: Schema.String }),
] as const;

export const BotTasksServer = [
  Schema.Struct({
    type: Schema.Literal("bot.tasks.list"),
    id: Schema.String,
    botId: Schema.String,
    counts: TaskCounts,
    rows: Schema.Array(TaskRow),
    cursor: Schema.optional(Schema.String),
  }),
  /** `delegation` is the task as Chat shows it; `steps` is every step of its worker's task list. */
  Schema.Struct({
    type: Schema.Literal("bot.task.detail"),
    ...TaskRef,
    delegation: Delegation,
    brief: Schema.String,
    steps: Schema.Array(WorkStep),
    commentCount: Schema.Number,
  }),
  /** Newest first. */
  Schema.Struct({ type: Schema.Literal("bot.task.activity"), ...TaskRef, events: Schema.Array(TaskEvent), cursor: Schema.optional(Schema.String) }),
  /** Newest first. */
  Schema.Struct({ type: Schema.Literal("bot.task.comments"), ...TaskRef, comments: Schema.Array(TaskComment), cursor: Schema.optional(Schema.String) }),
  Schema.Struct({ type: Schema.Literal("bot.task.comment"), ...TaskRef, comment: TaskComment }),
  /** Read again what is shown of task `taskId`, or of any for ""; `sections` names the parts that changed. */
  Schema.Struct({
    type: Schema.Literal("bot.tasks.changed"),
    botId: Schema.String,
    taskId: Schema.String,
    sections: Schema.optional(Schema.Array(Schema.Literal("list", "detail", "activity", "comments"))),
  }),
] as const;
