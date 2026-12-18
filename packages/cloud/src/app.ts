import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { HTTPException } from "hono/http-exception";
import { accountRouter } from "./routers/account/router.ts";
import { authRouter } from "./routers/auth/router.ts";
import { deviceLoginRouter } from "./routers/device-login/router.ts";
import { devicesRouter } from "./routers/devices/router.ts";
import { jwksRouter } from "./routers/jwks/router.ts";
import { machinesRouter } from "./routers/machines/router.ts";
import { rateLimit } from "./routers/shared/rate-limit.ts";
import type { AppEnv } from "./routers/shared/require-api-token.ts";
import { tokensRouter } from "./routers/tokens/router.ts";
import type { Deps } from "./shared/deps.ts";
import { Refusal } from "./shared/errors.ts";

export type { Deps } from "./shared/deps.ts";

const MAX_BODY_BYTES = 64 * 1024;

export function createApp(d: Deps) {
	const app = new Hono<AppEnv>();

	app.onError((err, c) => {
		if (err instanceof Refusal) return c.json({ error: err.code, ...err.extra }, err.status);
		// hono/validator throws a 400 for a body it can't parse, before the schema's hook runs.
		if (err instanceof HTTPException && err.status === 400) return c.json({ error: "invalid_request" }, 400);
		throw err;
	});

	app.use("*", async (c, next) => {
		await next();
		c.header("Cache-Control", c.res.headers.get("Cache-Control") ?? "no-store");
		c.header("X-Content-Type-Options", "nosniff");
		c.header("Strict-Transport-Security", "max-age=31536000");
	});

	app.use("*", rateLimit(d.requestLimit));
	app.post("/device/code", rateLimit(d.deviceCodeLimit));
	app.use(
		"*",
		bodyLimit({
			maxSize: MAX_BODY_BYTES,
			onError: () => {
				throw new Refusal(413, "body_too_large");
			},
		}),
	);

	app.route("/", jwksRouter(d));
	app.route("/", authRouter(d));
	app.route("/", tokensRouter(d));
	app.route("/", deviceLoginRouter(d));
	app.route("/", devicesRouter(d));
	app.route("/", accountRouter(d));
	app.route("/", machinesRouter(d));

	app.notFound((c) => c.json({ error: "not_found" }, 404));

	return app;
}
