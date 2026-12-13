import { Schema } from "effect";
import { MachinePolicy } from "./machine-policy.js";

export const CAP_HOST_LINKS = "host-links.v1";
const Id = Schema.String.pipe(Schema.pattern(/^[A-Za-z0-9_][A-Za-z0-9_-]{0,63}$/));
export const DirectLink = Schema.Struct({
  id: Id,
  sourceId: Id,
  targetId: Id,
  enabled: Schema.Boolean,
  lastUsed: Schema.Number.pipe(Schema.int()),
});
export const DirectDestination = Schema.Struct({
  address: Schema.String,
  port: Schema.Number.pipe(Schema.int(), Schema.between(1, 65535)),
  user: Schema.String,
  hostKey: Schema.String,
});
export const DirectLinkConfig = Schema.Struct({
  action: Schema.Literal("key", "accept", "connect", "revoke", "policy"),
  id: Id,
  sourceId: Id,
  targetId: Id,
  sourceName: Schema.optional(Schema.String),
  targetName: Schema.optional(Schema.String),
  publicKey: Schema.optional(Schema.String),
  destination: Schema.optional(DirectDestination),
  policy: Schema.optional(MachinePolicy),
}).pipe(Schema.filter(c => c.sourceId !== c.targetId));
export const HostLinksClient = [
  Schema.Struct({ type: Schema.Literal("host.links.list"), id: Schema.String }),
  Schema.Struct({ type: Schema.Literal("host.links.set"), id: Schema.String, sourceId: Id, targetId: Id, enabled: Schema.Boolean }).pipe(Schema.filter(c => c.sourceId !== c.targetId)),
  Schema.Struct({ type: Schema.Literal("host.links.configure"), id: Schema.String, config: DirectLinkConfig }),
] as const;
export const HostLinksServer = [
  Schema.Struct({ type: Schema.Literal("host.links.list"), links: Schema.Array(DirectLink) }),
  Schema.Struct({ type: Schema.Literal("host.links.configured"), id: Schema.String, publicKey: Schema.optional(Schema.String) }),
] as const;
