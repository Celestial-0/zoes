import type { MiddlewareHandler } from "hono";
import type { RateLimiter } from "../../shared/deps.ts";
import { Refusal } from "../../shared/errors.ts";
import { clientNetwork } from "./client-network.ts";
import type { AppEnv } from "./require-api-token.ts";

/** Fails open when the limiter is missing or errors. */
export const rateLimit =
	(limiter: RateLimiter | undefined): MiddlewareHandler<AppEnv> =>
	async (c, next) => {
		const network = clientNetwork(c.req.header("CF-Connecting-IP"));
		if (limiter && network) {
			const { success } = await limiter.limit({ key: network }).catch((e: unknown) => {
				console.error("rate limiter failed", e);
				return { success: true };
			});
			if (!success) throw new Refusal(429, "rate_limited");
		}
		await next();
	};
