import type { Context } from "hono";
import type { Deps } from "../../shared/deps.ts";
import { Refusal } from "../../shared/errors.ts";
import { b64url } from "../../shared/secrets.ts";
import { FindPendingDeviceUseCase } from "../../workflows/device-login/find-pending/usecase.ts";
import { contentSecurityPolicy } from "../device-login/pages.ts";
import { clientNetwork } from "./client-network.ts";
import type { AppEnv } from "./require-api-token.ts";

export type PageStatus = 200 | 400 | 403 | 404 | 410 | 429;

/** Each page gets a nonce of its own for the one style and script block it carries. */
export const html = (c: Context<AppEnv>, render: (nonce: string) => string, status: PageStatus = 200) => {
	const nonce = b64url(crypto.getRandomValues(new Uint8Array(16)));
	c.header("X-Frame-Options", "DENY");
	c.header("Content-Security-Policy", contentSecurityPolicy(nonce));
	return c.html(render(nonce), status);
};

export const clientIp = (c: Context<AppEnv>) => clientNetwork(c.req.header("CF-Connecting-IP"));

/** A 429 is the only refusal these pages answer themselves; they show it as a page, not as JSON. */
export async function unlessOutOfTries<T>(run: () => Promise<T>): Promise<T | null> {
	try {
		return await run();
	} catch (e) {
		if (e instanceof Refusal && e.status === 429) return null;
		throw e;
	}
}

/** Before sign-in the name of a waiting device is shown to anyone with its code, so each look costs the IP a try. */
export async function waitingDevice(d: Deps, c: Context<AppEnv>, code: string): Promise<string | null> {
	const found = await unlessOutOfTries(() => new FindPendingDeviceUseCase(d).execute({ code, userId: null, ip: clientIp(c) }));
	return found?.state === "pending" ? found.name : null;
}
