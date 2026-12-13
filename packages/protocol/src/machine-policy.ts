import { Schema } from "effect";

export const CAP_MACHINE_POLICY = "machine-policy.v1";
export const MachinePolicy = Schema.Struct({
  machineId: Schema.String,
  agentsFromOthers: Schema.Literal("ask", "run", "nothing"),
  highestAccess: Schema.Literal("ask", "edits", "auto", "full"),
});
export const MachineRequest = Schema.Struct({
  machineId: Schema.String,
  machineName: Schema.String,
  action: Schema.Literal("run", "remove", "link", "unlink", "move", "send"),
  title: Schema.String,
  projectId: Schema.String,
  projectName: Schema.String,
  access: Schema.Literal("ask", "edits", "auto", "full"),
  worktree: Schema.Boolean,
 bytes: Schema.optional(Schema.Number),
 files: Schema.optional(Schema.Number),
});
export const MachinePolicyClient = [
  Schema.Struct({ type: Schema.Literal("machine.policy.list"), id: Schema.String }),
  Schema.Struct({ type: Schema.Literal("machine.policy.set"), id: Schema.String, policy: MachinePolicy }),
] as const;
export const MachinePolicyServer = [
  Schema.Struct({ type: Schema.Literal("machine.policy.list"), policies: Schema.Array(MachinePolicy) }),
] as const;
