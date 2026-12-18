// Serves /v1/register and /v1/send (docs/mobile/protocol.md, Relay). It keeps no token database: a handle carries its
// token sealed, and only rate counters are kept. It logs ids, kinds, statuses and sizes, never payloads.
import { Hono } from "hono";
import type { APNs, Request as Push } from "./apns.ts";
import { clientNetwork } from "./client-network.ts";
import { type Kind, type Sealer, b64url, concat, verify } from "./handle.ts";
import { compact, rawField } from "./json.ts";
import type { Limits } from "./limit.ts";

/** APNs' cap, which the relay checks before APNs would. */
export const MaxPayload = 4096;
/** How far a send's timestamp may be from the relay's clock, in ms. */
export const Skew = 300_000;
/** How long a handle opens, in ms; the phone registers again on every hello. */
export const HandleTTL = 30 * 24 * 3_600_000;
const maxBody = 16 << 10;
const kinds = ["alert", "activity", "start"];
const envs = ["development", "production"];

export interface Deps {
	/** The bundle ids the relay pushes to. The first is the default for a phone that names none and for handles sealed before bundles were named. */
	bundles: string[];
	sealer: Sealer;
	apns: APNs;
	limits: Limits;
	now?: () => number;
	log?: (line: string) => void;
}

const utf8 = new TextEncoder();

// Go's json.Encoder: keys in the order given (callers sort them, as Go sorts a map's), then a newline.
const reply = (status: number, v: object) =>
	new Response(`${JSON.stringify(v)}\n`, { status, headers: { "Content-Type": "application/json" } });
const refuse = (status: number, reason: string) => reply(status, { reason });
const limited = (resetsAt: number) =>
	reply(429, { reason: "RateLimited", resetsAt: new Date(Math.floor(resetsAt / 1000) * 1000).toISOString().replace(".000Z", "Z") });

/** The body, or null once it passes maxBody: read as it streams in, so an oversized one is never held whole. */
async function read(req: Request): Promise<Uint8Array | null> {
	if (!req.body) return new Uint8Array();
	if (Number(req.headers.get("content-length")) > maxBody) return null;
	const reader = req.body.getReader();
	const chunks: Uint8Array[] = [];
	let size = 0;
	for (let r = await reader.read(); !r.done; r = await reader.read()) {
		size += r.value.length;
		if (size > maxBody) {
			await reader.cancel().catch(() => {});
			return null;
		}
		chunks.push(r.value);
	}
	return concat(...chunks);
}

/** The body as Go's json.Unmarshal into a struct would take it: an object (or null) whose fields have their types. */
function fields(body: Uint8Array, types: Record<string, "string" | "integer" | "any">): Record<string, unknown> | null {
	let v: unknown;
	try {
		v = JSON.parse(new TextDecoder().decode(body));
	} catch {
		return null;
	}
	if (v === null) return {};
	if (typeof v !== "object" || Array.isArray(v)) return null;
	const o = v as Record<string, unknown>;
	for (const [k, type] of Object.entries(types)) {
		const f = o[k];
		if (f === undefined || f === null || type === "any") continue;
		if (type === "string" ? typeof f !== "string" : !Number.isSafeInteger(f)) return null;
	}
	return o;
}

/** An APNs device token as hex: 32 bytes today, longer allowed. */
const validToken = (t: string) => /^(?:[0-9a-fA-F]{2}){8,100}$/.test(t);

export function relay(d: Deps) {
	const now = d.now ?? Date.now;
	const log = d.log ?? console.log;
	const app = new Hono();
	const ip = (req: Request) => req.headers.get("CF-Connecting-IP") ?? "";
	const bundleOf = (b: string | undefined) => b || d.bundles[0] || "";

	app.post("/v1/register", async (c) => {
		const t = now();
		const resets = await d.limits("register", clientNetwork(ip(c.req.raw)), t);
		if (resets !== undefined) return limited(resets);
		const body = await read(c.req.raw);
		if (!body) return refuse(413, "BodyTooLarge");
		const r = fields(body, { token: "string", kind: "string", env: "string", bundle: "string" });
		const [token, kind, env] = [r?.token ?? "", r?.kind ?? "", r?.env ?? ""] as string[];
		const bundle = bundleOf(r?.bundle as string | undefined);
		if (!r || !validToken(token!) || !kinds.includes(kind!) || !envs.includes(env!) || !d.bundles.includes(bundle)) {
			return refuse(400, "BadRegistration");
		}
		const expiresAt = Math.floor((t + HandleTTL) / 1000);
		const handle = await d.sealer.seal({ t: token!, k: kind!, e: env!, b: bundle, x: expiresAt });
		log(`register kind=${kind} env=${env} bundle=${bundle}`);
		return reply(200, { expiresAt, handle, secret: b64url(await d.sealer.secret(handle)) });
	});

	app.post("/v1/send", async (c) => {
		const t = now();
		const ts = c.req.header("X-Anywhere-Timestamp") ?? "";
		if (!/^[+-]?\d+$/.test(ts) || Math.abs(t - Number(ts) * 1000) > Skew) return refuse(401, "BadTimestamp");
		const body = await read(c.req.raw);
		if (!body) return refuse(413, "BodyTooLarge");
		const req = fields(body, { handle: "string", priority: "integer", expiration: "integer", collapseId: "string", payload: "any" });
		const handle = (req?.handle as string | undefined) ?? "";
		if (!req || !handle) return refuse(400, "BadRequest");
		if (!(await verify(await d.sealer.secret(handle), ts, body, c.req.header("X-Anywhere-Signature") ?? ""))) {
			return refuse(401, "BadSignature");
		}
		const tok = await d.sealer.open(handle);
		if (!tok) return refuse(410, "BadHandle");
		if (tok.x <= Math.floor(t / 1000)) return refuse(410, "ExpiredHandle");
		const bundle = bundleOf(tok.b);
		if (!d.bundles.includes(bundle)) return refuse(410, "BadHandle");
		const payload = rawField(compact(new TextDecoder().decode(body)), "payload");
		if (payload === undefined) return refuse(400, "BadPayload");
		const size = utf8.encode(payload).length;
		if (size > MaxPayload) return refuse(413, "PayloadTooLarge");
		const unfit = fits(tok.k, payload);
		if (unfit) return refuse(400, unfit);
		const priority = (req.priority as number | undefined) ?? 0;
		if (priority !== 5 && priority !== 10) return refuse(400, "BadPriority");
		const collapseId = (req.collapseId as string | undefined) ?? "";
		if (utf8.encode(collapseId).length > 64) return refuse(400, "BadCollapseId");
		for (const [scope, key] of [[tok.k as Kind, handle], ["send", ip(c.req.raw)]] as const) {
			const resets = await d.limits(scope, key, t);
			if (resets !== undefined) return limited(resets);
		}
		const push: Push = { token: tok.t, env: tok.e, topic: bundle, pushType: "alert", priority,
			expiration: (req.expiration as number | undefined) ?? 0, payload };
		if (tok.k === "alert") push.collapseId = collapseId;
		else [push.topic, push.pushType] = [`${bundle}.push-type.liveactivity`, "liveactivity"];
		let res;
		try {
			res = await d.apns.send(push, AbortSignal.timeout(20_000));
		} catch {
			log(`send kind=${tok.k} status=0 size=${size} apnsId=`);
			return reply(503, { retryAfter: 5 });
		}
		log(`send kind=${tok.k} status=${res.status} size=${size} apnsId=${res.id}`);
		if (res.status === 200) return reply(200, { apnsId: res.id });
		if (res.status === 410 || (res.status === 400 && (res.reason === "BadDeviceToken" || res.reason === "DeviceTokenNotForTopic"))) {
			return refuse(410, res.reason);
		}
		const providerToken = res.status === 403 && (res.reason === "ExpiredProviderToken" || res.reason === "InvalidProviderToken");
		if (res.status === 429 || res.status >= 500 || providerToken) {
			const after = res.retryAfter > 0 ? res.retryAfter : res.status === 429 ? 60 : res.status === 403 ? 1 : 30;
			return reply(503, { retryAfter: after });
		}
		return refuse(502, res.reason);
	});

	app.get("/healthz", () => new Response("ok\n", { headers: { "Content-Type": "text/plain; charset=utf-8" } }));
	for (const path of ["/v1/register", "/v1/send"]) {
		app.all(path, () => new Response("Method Not Allowed\n", { status: 405, headers: { Allow: "POST" } }));
	}
	app.notFound(() => new Response("404 page not found\n", { status: 404, headers: { "Content-Type": "text/plain; charset=utf-8" } }));
	return app;
}

/**
 * Why a payload doesn't suit its handle's kind, or "" when it does: only activity handles carry aps.event update or
 * end, only start handles event start with an alert; no kind sends background or critical pushes.
 */
export function fits(kind: string, payload: string): string {
	let p: unknown;
	try {
		p = JSON.parse(payload);
	} catch {
		return "BadPayload";
	}
	const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
	if (p !== null && !isObject(p)) return "BadPayload";
	const aps = p?.aps;
	if (!isObject(aps)) return "BadPayload";
	if ("content-available" in aps) return "BadPayload";
	const sound = aps.sound;
	if (isObject(sound) && Number.isSafeInteger(sound.critical) && sound.critical !== 0) return "BadPayload";
	const hasEvent = "event" in aps;
	if (hasEvent && aps.event !== null && typeof aps.event !== "string") return "BadPayload";
	const event = typeof aps.event === "string" ? aps.event : "";
	const alert = "alert" in aps;
	switch (kind) {
		case "alert":
			return hasEvent ? "BadPayload" : "";
		case "activity":
			return event === "update" || event === "end" ? "" : "BadPayload";
		case "start":
			return event === "start" && alert ? "" : "BadPayload";
	}
	return "BadPayload";
}
