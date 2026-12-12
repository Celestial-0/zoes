import { Schema } from "effect";
import { Access, ProviderId } from "./launch.js";

const Label = Schema.Literal("Bug", "Feature", "Docs", "Infra");
const TicketRun = Schema.Struct({
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  access: Schema.optional(Access),
  plan: Schema.optional(Schema.Boolean),
  name: Schema.optional(Schema.String),
  pr: Schema.optional(Schema.String),
  local: Schema.optional(Schema.Boolean),
  message: Schema.optional(Schema.String),
  options: Schema.optional(Schema.Record({ key: Schema.String, value: Schema.String })),
});

export const Ticket = Schema.Struct({
  id: Schema.String,
  title: Schema.String,
  prompt: Schema.String,
  provider: ProviderId,
  folder: Schema.String,
  base: Schema.optional(Schema.String),
  state: Schema.Literal("todo", "queued", "live", "closed"),
  order: Schema.Int,
  status: Schema.optional(Schema.Literal("starting", "working", "needsYou", "done", "failed", "stopped", "idle")),
  why: Schema.optional(Schema.String),
  agentId: Schema.optional(Schema.String),
  terminalId: Schema.optional(Schema.String),
  worktree: Schema.optional(Schema.String),
  createdAt: Schema.Number,
  changedAt: Schema.Number,
  closedAt: Schema.optional(Schema.Number),
  closedWhy: Schema.optional(Schema.Literal("closed", "merged", "deleted")),
  relaunch: Schema.optional(Schema.Boolean),
  number: Schema.optional(Schema.Int),
  priority: Schema.optional(Schema.Int),
  labels: Schema.optional(Schema.Array(Label)),
  /** The bot that filed it, absent for the owner; its name when it filed, kept after the bot is deleted; when the filing run started. */
  filedBy: Schema.optional(Schema.String),
  filedByName: Schema.optional(Schema.String),
  filedRunAt: Schema.optional(Schema.Number),
});
export type Ticket = typeof Ticket.Type;


/** What `board.save` carries; no `id` creates. */
export const TicketDraft = Schema.Struct({
  id: Schema.optional(Schema.String),
  title: Schema.String,
  prompt: Schema.String,
  provider: ProviderId,
  folder: Schema.String,
  base: Schema.optional(Schema.String),
  priority: Schema.optional(Schema.Int),
  labels: Schema.optional(Schema.Array(Label)),
  run: Schema.optional(TicketRun),
});
export type TicketDraft = typeof TicketDraft.Type;

export const TicketComment = Schema.Struct({
  id: Schema.Int,
  author: Schema.String,
  body: Schema.String,
  createdAt: Schema.Number,
  files: Schema.optional(Schema.Array(Schema.Struct({ id: Schema.Int, name: Schema.String, size: Schema.Int, storageKey: Schema.optional(Schema.String) }))),
});

const TicketRef = (type: "board.delete" | "board.start" | "board.close" | "board.reopen") =>
  Schema.Struct({ type: Schema.Literal(type), id: Schema.String, ticketId: Schema.NonEmptyString });

export const BoardClient = [
  Schema.Struct({ type: Schema.Literal("board.save"), id: Schema.String, ticket: TicketDraft, start: Schema.optional(Schema.Boolean) }),
  TicketRef("board.delete"),
  TicketRef("board.start"),
  TicketRef("board.close"),
  TicketRef("board.reopen"),
  Schema.Struct({ type: Schema.Literal("board.comments"), id: Schema.String, ticketId: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("board.comment"),
    id: Schema.String,
    ticketId: Schema.NonEmptyString,
    body: Schema.String,
    files: Schema.optional(Schema.Array(Schema.Struct({
      name: Schema.NonEmptyString,
      data: Schema.optional(Schema.String),
      stored: Schema.optional(Schema.Boolean),
    }))),
  }),
  Schema.Struct({ type: Schema.Literal("board.comment.file"), id: Schema.String, ticketId: Schema.NonEmptyString, fileId: Schema.Int }),
  Schema.Struct({
    type: Schema.Literal("board.move"),
    id: Schema.String,
    ticketId: Schema.NonEmptyString,
    column: Schema.Literal("todo", "queued"),
    before: Schema.optional(Schema.String),
  }),
  Schema.Struct({ type: Schema.Literal("board.limit"), id: Schema.String, limit: Schema.Int }),
] as const;
