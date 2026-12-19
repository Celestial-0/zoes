import { Schema } from "effect";

export const CAP_DESIGN = "design.v1";
/** The messages an agent's Design tools use. Offered only to a local owner desktop that has `design.v1`. */
export const CAP_DESIGN_AGENT = "design-agent.v1";

/** The `code` of an `error` reply to a design verb. */
export const DesignErrorCode = Schema.Literal(
  "design_conflict",
  "design_invalid",
  "design_not_found",
  "design_too_large",
  "design_no_project",
  "design_no_page",
  /** `design.bind`: the design is in another project than the chat's, or its project or host is gone. */
  "design_forbidden",
);
export type DesignErrorCode = typeof DesignErrorCode.Type;

/** The most decoded bytes of HTML one revision holds. */
export const MAX_DESIGN_DOCUMENT = 512 * 1024;

export const DesignFolder = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  createdAt: Schema.Number,
});
export type DesignFolder = typeof DesignFolder.Type;

/** A design without its document; `projectId` is null once its project was removed, `folderId` when it is Unfiled. */
export const DesignSummary = Schema.Struct({
  id: Schema.String,
  projectId: Schema.NullOr(Schema.String),
  folderId: Schema.NullOr(Schema.String),
  title: Schema.String,
  contentRev: Schema.Int,
  originHostId: Schema.String,
  createdAt: Schema.Number,
  updatedAt: Schema.Number,
});
export type DesignSummary = typeof DesignSummary.Type;

export const DesignClient = [
  Schema.Struct({ type: Schema.Literal("design.list"), id: Schema.String, cursor: Schema.optional(Schema.String) }),
  Schema.Struct({ type: Schema.Literal("design.get"), id: Schema.String, designId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("design.import"), id: Schema.String, agentId: Schema.String, callId: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("design.save"),
    id: Schema.String,
    designId: Schema.String,
    expectedContentRev: Schema.Int,
    /** The HTML, base64. */
    document: Schema.String,
  }),
  Schema.Struct({
    type: Schema.Literal("design.folder.create"),
    id: Schema.String,
    createId: Schema.String,
    name: Schema.String,
    expectedCatalogVersion: Schema.Int,
    designIds: Schema.optional(Schema.Array(Schema.String)),
  }),
  Schema.Struct({
    type: Schema.Literal("design.folder.rename"),
    id: Schema.String,
    folderId: Schema.String,
    name: Schema.String,
    expectedCatalogVersion: Schema.Int,
  }),
  Schema.Struct({
    type: Schema.Literal("design.folder.delete"),
    id: Schema.String,
    folderId: Schema.String,
    expectedCatalogVersion: Schema.Int,
  }),
  Schema.Struct({
    type: Schema.Literal("design.move"),
    id: Schema.String,
    designIds: Schema.Array(Schema.String),
    /** Required: a folder id, or null for Unfiled. */
    folderId: Schema.NullOr(Schema.String),
    expectedCatalogVersion: Schema.Int,
  }),
] as const;

export const DesignServer = [
  Schema.Struct({
    type: Schema.Literal("design.list"),
    id: Schema.String,
    catalogVersion: Schema.Int,
    folders: Schema.Array(DesignFolder),
    designs: Schema.Array(DesignSummary),
    nextCursor: Schema.optional(Schema.String),
  }),
  Schema.Struct({
    type: Schema.Literal("design.get"),
    id: Schema.String,
    design: DesignSummary,
    /** The HTML, base64. */
    document: Schema.String,
  }),
  Schema.Struct({
    type: Schema.Literal("design.changed"),
    catalogVersion: Schema.Int,
    designId: Schema.optional(Schema.String),
    contentRev: Schema.optional(Schema.Int),
  }),
] as const;

export const DesignViewport = Schema.Struct({ name: Schema.String, width: Schema.Int, height: Schema.Int });
export type DesignViewport = typeof DesignViewport.Type;

/** An element's bounds in CSS pixels from the page's top left. */
export const DesignBox = Schema.Struct({ x: Schema.Number, y: Schema.Number, width: Schema.Number, height: Schema.Number });

/** What a selector matched in one capture; `box` only for a unique match. */
export const DesignTargetMeasure = Schema.Struct({
  selector: Schema.String,
  matches: Schema.Int,
  box: Schema.optional(DesignBox),
});

/** One viewport's PNG: a file the desktop wrote on this computer, not bytes on the socket. */
export const DesignCapture = Schema.Struct({
  viewport: DesignViewport,
  path: Schema.String,
  pixelWidth: Schema.Int,
  pixelHeight: Schema.Int,
  targets: Schema.optional(Schema.Array(DesignTargetMeasure)),
});

export const DESIGN_ACTIVITY_PHASES = ["inspect", "edit", "saved", "done", "failed", "cancelled"] as const;
export const DesignActivityPhase = Schema.Literal(...DESIGN_ACTIVITY_PHASES);

export const DesignAgentClient = [
  /** Binds the chat to a design (the owner's choice) and says this desktop presents it. Answered with `ack`. Send it again after a reconnect. */
  Schema.Struct({ type: Schema.Literal("design.bind"), id: Schema.String, designId: Schema.String, agentId: Schema.String }),
  /** Answers a `design.review` with its id. `ok` carries captures; `unavailable` a reason; `stale` the revision the desktop has. */
  Schema.Struct({
    type: Schema.Literal("design.reviewResult"),
    id: Schema.String,
    status: Schema.Literal("ok", "unavailable", "stale"),
    designId: Schema.String,
    contentRev: Schema.Int,
    reason: Schema.optional(Schema.String),
    captures: Schema.optional(Schema.Array(DesignCapture)),
  }),
] as const;

export const DesignAgentServer = [
  Schema.Struct({
    type: Schema.Literal("design.review"),
    id: Schema.String,
    agentId: Schema.String,
    designId: Schema.String,
    contentRev: Schema.Int,
    viewports: Schema.Array(DesignViewport),
    targets: Schema.optional(Schema.Array(Schema.String)),
    /** Unix milliseconds. */
    deadline: Schema.Number,
  }),
  Schema.Struct({ type: Schema.Literal("design.reviewCancel"), id: Schema.String }),
  /** Transient: never in a timeline, the catalog feed or a replay. Drop an older `seq` and anything after the operation's last phase. */
  Schema.Struct({
    type: Schema.Literal("design.activity"),
    hostId: Schema.String,
    designId: Schema.String,
    contentRev: Schema.Int,
    agentId: Schema.String,
    operationId: Schema.String,
    seq: Schema.Int,
    phase: DesignActivityPhase,
    target: Schema.optional(Schema.Struct({ selector: Schema.String })),
  }),
] as const;
