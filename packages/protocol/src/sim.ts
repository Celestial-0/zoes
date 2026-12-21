import { Schema } from "effect";

/** This machine streams its devices and simulators to a page pocketd serves. */
export const CAP_SIM = "sim.v1";

export const SimClient = [Schema.Struct({ type: Schema.Literal("sim.open"), id: Schema.String })] as const;

export const SimServer = [
  /** The page that shows and drives the Simulator; its URL carries the token the page's requests need. */
  Schema.Struct({ type: Schema.Literal("sim.opened"), id: Schema.String, url: Schema.String }),
] as const;
