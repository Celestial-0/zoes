import { and, eq, inArray, lt, sql } from "drizzle-orm";
import { codeTries, deviceCodes } from "../../../cores/entities/schema.ts";
import type { Deps } from "../../../shared/deps.ts";
import { Refusal } from "../../../shared/errors.ts";
import { sha256Hex } from "../../../shared/secrets.ts";

export const WRONG_TRIES_LIMIT = 10;
const WINDOW_MS = 10 * 60 * 1000;

/**
 * `ip` is `CF-Connecting-IP`, an IPv6 one as its /64. Requests without it share one bucket, so leaving the header out never escapes the limit.
 * `userId` is null before sign-in, when only the IP is counted.
 */
export interface TryingClient {
	ip: string | null;
	userId: string | null;
}

export interface Ticket {
	keys: string[];
	windowStart: Date;
}

const windowStart = (now: Date) => new Date(Math.floor(now.getTime() / WINDOW_MS) * WINDOW_MS);

async function keysOf(c: TryingClient): Promise<string[]> {
	const ip = `ip:${await sha256Hex(c.ip ?? "")}`;
	return c.userId ? [ip, `account:${c.userId}`] : [ip];
}

/**
 * Takes one try before the code is looked at, in a single upsert, so requests that arrive together can't all slip under the limit.
 * A right code gives its try back, and so does a refused one; a wrong code keeps it.
 * @throws {Refusal} 429 when the IP or the account is out of tries.
 */
export async function takeTry(d: Deps, c: TryingClient): Promise<Ticket> {
	const start = windowStart(d.now());
	const keys = await keysOf(c);
	const rows = await d.db
		.insert(codeTries)
		.values(keys.map((key) => ({ key, windowStart: start, count: 1 })))
		.onConflictDoUpdate({ target: [codeTries.key, codeTries.windowStart], set: { count: sql`${codeTries.count} + 1` } })
		.returning({ count: codeTries.count });
	await d.db.delete(codeTries).where(lt(codeTries.windowStart, start));
	const ticket = { keys, windowStart: start };
	if (rows.some((r) => r.count > WRONG_TRIES_LIMIT)) {
		await giveBackTry(d, ticket);
		throw new Refusal(429, "too_many_tries");
	}
	return ticket;
}

export async function giveBackTry(d: Deps, t: Ticket): Promise<void> {
	await d.db
		.update(codeTries)
		.set({ count: sql`${codeTries.count} - 1` })
		.where(and(inArray(codeTries.key, t.keys), eq(codeTries.windowStart, t.windowStart)));
}

/** A code that exists but isn't waiting expired or was used; one that was never issued is wrong. */
export async function whyNotWaiting(d: Deps, userCode: string | null): Promise<"expired" | "wrong"> {
	if (!userCode) return "wrong";
	const [row] = await d.db.select({ userCode: deviceCodes.userCode }).from(deviceCodes).where(eq(deviceCodes.userCode, userCode));
	return row ? "expired" : "wrong";
}
