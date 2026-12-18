import { createApp } from "./app.ts";
import { connect } from "./infra/database/db.ts";
import { type ProviderEnv, providersFromEnv } from "./infra/providers/providers.ts";
import { appScheme } from "./shared/app-scheme.ts";
import type { RateLimiter } from "./shared/deps.ts";
import { loadSigningKeys, type SigningKeys } from "./shared/jwt.ts";
import { type Sealer, sealer } from "./shared/secrets.ts";

interface Env extends ProviderEnv {
	HYPERDRIVE: { connectionString: string };
	SIGNING_KEYS: string;
	STATE_KEY: string;
	APP_SCHEME: string;
	WEB_ORIGIN?: string;
	API_ORIGIN?: string;
	REQUEST_LIMIT?: RateLimiter;
	DEVICE_CODE_LIMIT?: RateLimiter;
}

interface ExecutionContext {
	waitUntil(p: Promise<unknown>): void;
}

let secrets: { raw: string; keys: SigningKeys; sealer: Promise<Sealer> } | undefined;

function loadSecrets(env: Env) {
	const raw = `${env.SIGNING_KEYS}\n${env.STATE_KEY}`;
	if (secrets?.raw !== raw) {
		if (!env.STATE_KEY) throw new Error("STATE_KEY is not set");
		secrets = { raw, keys: loadSigningKeys(env.SIGNING_KEYS), sealer: sealer(env.STATE_KEY) };
	}
	return secrets;
}

export default {
	async fetch(req: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
		const s = loadSecrets(env);
		// The public keys come from the secret alone, so serving them never waits on Postgres.
		if (new URL(req.url).pathname === "/.well-known/jwks.json") return Response.json(s.keys.jwks, { headers: { "Cache-Control": "public, max-age=300" } });
		const scheme = appScheme(env.APP_SCHEME);
		const { db, close } = connect(env.HYPERDRIVE.connectionString);
		try {
			const now = () => new Date();
			const app = createApp({
				db,
				now,
				providers: providersFromEnv(env, now),
				keys: s.keys,
				sealer: await s.sealer,
				appScheme: scheme,
				webOrigin: env.WEB_ORIGIN ? new URL(env.WEB_ORIGIN).origin : undefined,
				apiOrigin: env.API_ORIGIN ? new URL(env.API_ORIGIN).origin : undefined,
				requestLimit: env.REQUEST_LIMIT,
				deviceCodeLimit: env.DEVICE_CODE_LIMIT,
			});
			return await app.fetch(req);
		} finally {
			ctx.waitUntil(close().catch(() => {}));
		}
	},
};
