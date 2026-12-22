import { Schema } from "effect";

export const CAP_SHARE_WORK = "share-work.v1";
export const MachineTasks = Schema.Struct({
  machineId: Schema.String,
  limit: Schema.Number.pipe(Schema.int(), Schema.between(1, 32)),
  throughMac: Schema.Boolean,
});
export const TaskRequest = Schema.Struct({
  type: Schema.Literal("task.request"),
  requestId: Schema.String,
  caller: Schema.String,
  projectId: Schema.optional(Schema.String),
  machineId: Schema.String,
  agent: Schema.String,
  model: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.String),
  title: Schema.String,
  brief: Schema.String,
  os: Schema.optional(Schema.Literal("macos", "linux")),
});
export const TaskResult = Schema.Struct({
  access: Schema.optional(Schema.Literal("ask", "edits", "auto", "full")),
  type: Schema.Literal("task.result"),
  requestId: Schema.String,
  machineId: Schema.String,
  machineName: Schema.String,
  summary: Schema.String,
  branch: Schema.optional(Schema.String),
  error: Schema.optional(Schema.String),
});
export const ShareWorkClient = [
  Schema.Struct({ type: Schema.Literal("machine.tasks.list"), id: Schema.String }),
  Schema.Struct({ type: Schema.Literal("machine.tasks.set"), id: Schema.String, settings: MachineTasks }),
  Schema.Struct({ type: Schema.Literal("task.bridge"), id: Schema.String, enabled: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literal("task.result"), id: Schema.String, result: TaskResult }),
] as const;
export const ShareWorkServer = [
  Schema.Struct({ type: Schema.Literal("machine.tasks.list"), items: Schema.Array(MachineTasks) }),
  TaskRequest,
] as const;
