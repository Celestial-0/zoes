import { drizzle } from "drizzle-orm/node-postgres";
import type { PgDatabase, PgQueryResultHKT } from "drizzle-orm/pg-core";
import pg from "pg";

export type Db = PgDatabase<PgQueryResultHKT>;

class LazyClient extends pg.Client {
	#ready?: Promise<unknown>;

	override query = (async (...args: Parameters<pg.Client["query"]>) => {
		await (this.#ready ??= this.connect());
		return super.query(...args);
	}) as unknown as pg.Client["query"];
}

/** One connection for one request, opened by its first query; Hyperdrive pools them. */
export function connect(connectionString: string): { db: Db; close(): Promise<void> } {
	const client = new LazyClient({ connectionString });
	return { db: drizzle(client), close: () => client.end() };
}
