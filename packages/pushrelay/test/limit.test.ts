import { describe, expect, it } from "vitest";
import { type Bucket, fullAt, take } from "../src/limit.ts";

describe("limit", () => {
	it("a bucket lets its burst through then refills at its rate", () => {
		const rate = { perHour: 120, burst: 10 };
		const now = 1_000_000;
		let b: Bucket | undefined;
		for (let i = 0; i < 10; i++) {
			const r = take(b, rate, now);
			expect(r.resetsAt, `take ${i}`).toBeUndefined();
			b = r.bucket;
		}
		const refused = take(b, rate, now);
		expect(refused.resetsAt).toBe(now + 30_000);
		expect(take(refused.bucket, rate, now + 30_000).resetsAt).toBeUndefined();
		expect(take(undefined, rate, now).resetsAt).toBeUndefined();
	});

	it("an older request arriving late cannot undo a refill", () => {
		const rate = { perHour: 3600, burst: 2 };
		const first = take(undefined, rate, 1000);
		const late = take(first.bucket, rate, 900);
		expect(late.resetsAt).toBeUndefined();
		expect(late.bucket).toEqual({ tokens: 0, at: 1000 });
		expect(take(late.bucket, rate, 900).resetsAt).toBe(2000);
	});

	it("a bucket is full again, and can be forgotten, once its spent tokens refill", () => {
		const rate = { perHour: 3600, burst: 2 };
		const { bucket } = take(take(undefined, rate, 0).bucket, rate, 0);
		expect(fullAt(bucket, rate)).toBe(2000);
		expect(take(bucket, rate, 2000).bucket.tokens).toBe(1);
	});
});
