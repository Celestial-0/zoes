// Token buckets: PerHour tokens an hour refill a bucket holding at most Burst. Times are unix milliseconds.

export interface Rate {
	perHour: number;
	burst: number;
}

export interface Bucket {
	tokens: number;
	at: number;
}

/** Spends one token of `bucket` (a full one when undefined). When it is empty, resetsAt is when the next token arrives. */
export function take(bucket: Bucket | undefined, rate: Rate, now: number): { bucket: Bucket; resetsAt?: number } {
	// Requests from different isolates can reach the same bucket out of order.
	if (bucket) now = Math.max(now, bucket.at);
	const perMs = rate.perHour / 3_600_000;
	const tokens = bucket ? Math.min(rate.burst, bucket.tokens + (now - bucket.at) * perMs) : rate.burst;
	// All configured rates refill a token in a whole number of milliseconds.
	// Compare at that precision so a fractional rounding error cannot refuse a
	// request with a zero wait at the advertised refill time.
	const wait = Math.round((1 - tokens) / perMs);
	if (wait > 0) return { bucket: { tokens, at: now }, resetsAt: now + wait };
	return { bucket: { tokens: Math.max(0, tokens - 1), at: now } };
}

/** When `bucket` is full again, and so can be forgotten. */
export function fullAt(bucket: Bucket, rate: Rate): number {
	return bucket.at + Math.ceil((rate.burst - bucket.tokens) / (rate.perHour / 3_600_000));
}

/** Where buckets live: each scope has its Rate, and each key in it its own bucket. Returns resetsAt when refused. */
export type Limits = (scope: Scope, key: string, now: number) => Promise<number | undefined>;

export const Rates = {
	alert: { perHour: 120, burst: 10 },
	activity: { perHour: 900, burst: 30 },
	start: { perHour: 12, burst: 3 },
	send: { perHour: 3600, burst: 120 },
	register: { perHour: 120, burst: 20 },
} satisfies Record<string, Rate>;

export type Scope = keyof typeof Rates;
