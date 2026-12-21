import { Schema } from "effect";

export const CAP_SESSION_MOVE = "session-move.v1";
export const CAP_SESSION_MOVE_OPTIONS = "session-move-options.v1";
export const MoveHeld = Schema.Struct({ id: Schema.String, text: Schema.String });
export const SessionMove = Schema.Struct({
  requestId: Schema.String,
  agentId: Schema.String,
  machineId: Schema.String,
  machineName: Schema.String,
  sourceMachine: Schema.String,
  sourceName: Schema.String,
  sourcePath: Schema.String,
  provider: Schema.String,
  state: Schema.Literal("waiting", "packing", "sending", "opening", "moved", "failed", "cancelled"),
  step: Schema.Literal("packing", "sending", "opening"),
  commits: Schema.Int,
  files: Schema.Int,
  bytes: Schema.Int,
  newAgentId: Schema.optional(Schema.String),
  newPath: Schema.optional(Schema.String),
  reason: Schema.optional(Schema.String),
  detail: Schema.optional(Schema.String),
  movedAt: Schema.optional(Schema.Int),
  summaryOnly: Schema.Boolean,
  canDelete: Schema.Boolean,
  oldDeleted: Schema.Boolean,
  needsConfirm: Schema.Boolean,
  held: Schema.Array(MoveHeld),
  askedBy: Schema.String,
  allowedBy: Schema.String,
});
export type SessionMove = typeof SessionMove.Type;
export const SessionMoveClient = [
  Schema.Struct({ type: Schema.Literal("session.move"), id: Schema.String, requestId: Schema.String, agentId: Schema.String, machineId: Schema.String, now: Schema.Boolean, files: Schema.optional(Schema.Array(Schema.String)), worktree: Schema.optional(Schema.String), into: Schema.optional(Schema.String), copy: Schema.optional(Schema.Boolean) }),
  Schema.Struct({ type: Schema.Literal("session.move.list"), id: Schema.String }),
  Schema.Struct({ type: Schema.Literal("session.move.now"), id: Schema.String, requestId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("session.move.cancel"), id: Schema.String, requestId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("session.move.retry"), id: Schema.String, requestId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("session.move.delete"), id: Schema.String, requestId: Schema.String, force: Schema.Boolean }),
] as const;
export const SessionMoveServer = [
  Schema.Struct({ type: Schema.Literal("session.move.list"), moves: Schema.Array(SessionMove) }),
  Schema.Struct({ type: Schema.Literal("session.move.update"), move: SessionMove }),
] as const;
