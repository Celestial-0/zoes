import { Schema } from "effect";

export const CAP_DESIGN = "design.v1";

/** The `code` of an `error` reply to a design verb. */
export const DesignErrorCode = Schema.Literal(
  "design_conflict",
  "design_invalid",
  "design_not_found",
  "design_too_large",
  "design_no_project",
  "design_no_page",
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
