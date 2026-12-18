import { describe, expect, it } from "vitest";
import { apns, parseKey } from "../src/apns.ts";
import { b64url, fromB64url, sealer, sign } from "../src/handle.ts";
import { Rates } from "../src/limit.ts";
import { HandleTTL, MaxPayload, relay } from "../src/relay.ts";
import { fakeAPNs, memoryLimits, p8 } from "./fake.ts";

const token = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const devBundle = "dev.mingo.anywhere.dev";
const alertPayload = '{"aps":{"alert":{"title":"Zoes","body":"A session needs you"},"mutable-content":1,"category":"PERM"},"e":"x"}';

interface Registered {
	handle: string;
	secret: string;
	expiresAt: number;
}

async function harness() {
	const f = fakeAPNs();
	const h = { now: 1761300000_000, apns: f, bundles: ["dev.mingo.anywhere", devBundle], logs: [] as string[] };
	const now = () => h.now;
	const s = await sealer(new Uint8Array(32).fill(7), new Uint8Array(32).fill(8));
	const app = relay({
		bundles: h.bundles, sealer: s, now, limits: memoryLimits(), log: (l) => h.logs.push(l),
		apns: apns({ keyId: "K", teamId: "T", key: await parseKey((await p8()).pem), fetch: f.fetch, now,
			hosts: { development: "https://fake", production: "https://fake" } }),
	});
	const post = (path: string, body: string, headers: Record<string, string> = {}) => app.request(path, { method: "POST", body, headers });
	async function registerWith(body: string): Promise<Registered> {
		const res = await post("/v1/register", body);
		expect(res.status, await res.clone().text()).toBe(200);
		return res.json();
	}
	const register = (tok: string, kind: string, env: string) => registerWith(JSON.stringify({ token: tok, kind, env }));
	const registerFor = (bundle: string, kind: string) => registerWith(JSON.stringify({ token, kind, env: "development", bundle }));
	/** Signs body with the handle's secret at ts, as pocketd does. */
	async function sendAt(reg: Pick<Registered, "secret">, ts: number, body: string) {
		const stamp = String(ts);
		const sig = await sign(fromB64url(reg.secret)! as Uint8Array<ArrayBuffer>, stamp, new TextEncoder().encode(body));
		const res = await post("/v1/send", body, { "X-Anywhere-Timestamp": stamp, "X-Anywhere-Signature": sig });
		return { status: res.status, body: (await res.json()) as Record<string, unknown> };
	}
	const send = (reg: Pick<Registered, "secret">, body: string) => sendAt(reg, Math.floor(h.now / 1000), body);
	return Object.assign(h, { app, sealer: s, post, register, registerFor, sendAt, send });
}

const sendBody = (reg: Pick<Registered, "handle">, priority: number, payload: string) =>
	`{"handle":"${reg.handle}","priority":${priority},"expiration":1761303600,"collapseId":"c1","payload":${payload}}`;

describe("relay", () => {
	it("registers from one IPv6 /64 share a limit, and another /64 has its own", async () => {
		const h = await harness();
		const from = (ip: string) => h.post("/v1/register", JSON.stringify({ token, kind: "alert", env: "production" }), { "CF-Connecting-IP": ip });
		for (let i = 1; i <= Rates.register.burst; i++) expect((await from(`2001:db8:1:2::${i}`)).status).toBe(200);
		expect((await from("2001:db8:1:2::ffff")).status).toBe(429);
		expect((await from("2001:db8:1:3::1")).status).toBe(200);
	});

	it("a registered alert handle reaches its token through APNs", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "development");
		expect(reg.expiresAt).toBe((h.now + HandleTTL) / 1000);
		expect(reg.secret).not.toBe("");
		expect(reg.handle).not.toContain(token);
		const { status, body } = await h.send(reg, sendBody(reg, 10, alertPayload));
		expect(status).toBe(200);
		expect(h.apns.pushes).toHaveLength(1);
		const got = h.apns.pushes[0]!;
		expect(got.url).toBe(`https://fake/3/device/${token}`);
		expect(got.body).toBe(alertPayload);
		const hd = got.headers;
		expect([hd.get("apns-topic"), hd.get("apns-push-type"), hd.get("apns-priority"), hd.get("apns-collapse-id"), hd.get("apns-expiration")])
			.toEqual(["dev.mingo.anywhere", "alert", "10", "c1", "1761303600"]);
		expect(body.apnsId).toBe(hd.get("apns-id"));
		expect(h.logs.join("\n")).not.toContain("A session needs you");
	});

	it("replies byte for byte as the Go relay did", async () => {
		const h = await harness();
		const res = await h.post("/v1/register", JSON.stringify({ token, kind: "alert", env: "production" }));
		const text = await res.text();
		expect(res.headers.get("content-type")).toBe("application/json");
		expect(text).toMatch(/^\{"expiresAt":\d+,"handle":"[\w-]+","secret":"[\w-]{43}"\}\n$/);
		const reg = JSON.parse(text) as Registered;
		const sent = await h.app.request("/v1/send", { method: "POST", body: sendBody(reg, 10, alertPayload),
			headers: { "X-Anywhere-Timestamp": "1", "X-Anywhere-Signature": "x" } });
		expect(await sent.text()).toBe('{"reason":"BadTimestamp"}\n');
		const health = await h.app.request("/healthz");
		expect([health.status, await health.text()]).toEqual([200, "ok\n"]);
		expect((await h.app.request("/v1/send")).status).toBe(405);
		expect((await h.app.request("/nope")).status).toBe(404);
	});

	it("forwards the payload's own bytes, compacted, as the Go relay did", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		const payload = '{ "aps" : { "alert" : "\\u003cb\\u003e 1.0" } , "n" : 1.50 }';
		expect((await h.send(reg, sendBody(reg, 10, payload))).status).toBe(200);
		expect(h.apns.pushes[0]!.body).toBe('{"aps":{"alert":"\\u003cb\\u003e 1.0"},"n":1.50}');
	});

	it("a body over 16 KiB is refused without being read whole, even with no Content-Length", async () => {
		const h = await harness();
		let pulled = 0;
		const body = new ReadableStream<Uint8Array>({
			pull(c) {
				if (++pulled > 64) return c.close();
				c.enqueue(new Uint8Array(1024).fill(32));
			},
		});
		const res = await h.app.request("/v1/register", { method: "POST", body, duplex: "half" } as RequestInit);
		expect([res.status, await res.json()]).toEqual([413, { reason: "BodyTooLarge" }]);
		expect(pulled).toBeLessThan(20);
	});

	it("activity and start handles push as live activities without collapse", async () => {
		const h = await harness();
		const activity = await h.register(token, "activity", "production");
		const start = await h.register(token, "start", "production");
		expect((await h.send(activity, sendBody(activity, 5, '{"aps":{"event":"update","content-state":{"working":1}}}'))).status).toBe(200);
		expect((await h.send(start, sendBody(start, 10, '{"aps":{"event":"start","alert":{"title":"a","body":"b"},"content-state":{}}}'))).status).toBe(200);
		expect(h.apns.pushes).toHaveLength(2);
		for (const p of h.apns.pushes) {
			expect([p.headers.get("apns-topic"), p.headers.get("apns-push-type"), p.headers.get("apns-collapse-id")])
				.toEqual(["dev.mingo.anywhere.push-type.liveactivity", "liveactivity", null]);
		}
	});

	it("a registration that is not a token, kind and env is refused", async () => {
		const h = await harness();
		for (const body of [
			'{"token":"zz","kind":"alert","env":"production"}',
			`{"token":"${token}","kind":"background","env":"production"}`,
			`{"token":"${token}","kind":"alert","env":"staging"}`,
			`{"token":${JSON.stringify(token.split(""))},"kind":"alert","env":"production"}`,
			"not json",
		]) {
			const res = await h.post("/v1/register", body);
			expect(res.status, body).toBe(400);
			expect(await res.json()).toEqual({ reason: "BadRegistration" });
		}
	});

	it("a send is refused for a bad signature, stale timestamp or expired handle", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		const body = sendBody(reg, 10, alertPayload);
		const at = Math.floor(h.now / 1000);
		expect(await h.sendAt(reg, at - 301, body)).toEqual({ status: 401, body: { reason: "BadTimestamp" } });
		expect(await h.sendAt(reg, at + 301, body)).toEqual({ status: 401, body: { reason: "BadTimestamp" } });
		expect((await h.sendAt(reg, at - 300, body)).status).toBe(200);
		const other = await h.register(token, "alert", "production");
		expect(await h.send({ secret: other.secret }, body)).toEqual({ status: 401, body: { reason: "BadSignature" } });
		h.now += HandleTTL;
		expect(await h.send(reg, body)).toEqual({ status: 410, body: { reason: "ExpiredHandle" } });
		expect(h.apns.pushes).toHaveLength(1);
	});

	it("a payload over the cap or not fitting its kind is refused", async () => {
		const h = await harness();
		const alert = await h.register(token, "alert", "production");
		const activity = await h.register(token, "activity", "production");
		const start = await h.register(token, "start", "production");
		const big = `{"aps":{"alert":"${"x".repeat(MaxPayload)}"}}`;
		expect(await h.send(alert, sendBody(alert, 10, big))).toEqual({ status: 413, body: { reason: "PayloadTooLarge" } });
		for (const [reg, payload] of [
			[alert, '{"aps":{"event":"update"}}'],
			[alert, '{"aps":{"content-available":1}}'],
			[alert, '{"aps":{"alert":"x","sound":{"critical":1,"name":"default"}}}'],
			[alert, '{"e":"no aps"}'],
			[alert, "null"],
			[activity, '{"aps":{"event":"start","alert":"x"}}'],
			[activity, '{"aps":{"content-state":{}}}'],
			[start, '{"aps":{"event":"start"}}'],
			[start, '{"aps":{"event":"update","alert":"x"}}'],
		] as const) {
			expect(await h.send(reg, sendBody(reg, 10, payload)), payload).toEqual({ status: 400, body: { reason: "BadPayload" } });
		}
		expect(await h.send(alert, sendBody(alert, 7, alertPayload))).toEqual({ status: 400, body: { reason: "BadPriority" } });
		const long = sendBody(alert, 10, alertPayload).replace('"c1"', `"${"c".repeat(65)}"`);
		expect(await h.send(alert, long)).toEqual({ status: 400, body: { reason: "BadCollapseId" } });
		expect(h.apns.pushes).toHaveLength(0);
	});

	it("an alert handle is limited to its burst then refills at its hourly rate", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		const body = sendBody(reg, 10, alertPayload);
		for (let i = 0; i < 10; i++) expect((await h.send(reg, body)).status, `send ${i}`).toBe(200);
		expect(await h.send(reg, body)).toEqual({ status: 429, body: { reason: "RateLimited", resetsAt: new Date(h.now + 30_000).toISOString().replace(".000Z", "Z") } });
		const other = await h.register(token, "alert", "production");
		expect((await h.send(other, sendBody(other, 10, alertPayload))).status).toBe(200);
		h.now += 30_000;
		expect((await h.send(reg, body)).status).toBe(200);
	});

	it("the advertised retry second is late enough to send again", async () => {
		const h = await harness();
		h.now += 750;
		const reg = await h.register(token, "alert", "production");
		const body = sendBody(reg, 10, alertPayload);
		for (let i = 0; i < 10; i++) expect((await h.send(reg, body)).status).toBe(200);
		const refusal = await h.send(reg, body);
		expect(refusal.status).toBe(429);
		h.now = Date.parse(String(refusal.body.resetsAt));
		expect((await h.send(reg, body)).status).toBe(200);
	});

	it("a refused start does not delay a refill on an exact second", async () => {
		const h = await harness();
		const reg = await h.register(token, "start", "production");
		const body = sendBody(reg, 10, '{"aps":{"event":"start","alert":{"title":"a","body":"b"},"content-state":{}}}');
		for (let i = 0; i < Rates.start.burst; i++) expect((await h.send(reg, body)).status).toBe(200);
		const refill = h.now + 300_000;
		h.now += 23;
		const refusal = await h.send(reg, body);
		expect(refusal.status).toBe(429);
		expect(Date.parse(String(refusal.body.resetsAt))).toBe(refill);
		h.now = refill;
		expect((await h.send(reg, body)).status).toBe(200);
	});

	it("one address is limited across handles", async () => {
		const h = await harness();
		for (let i = 0; i < 20; i++) await h.register(`${token.slice(0, -2)}${i % 10}0`, "alert", "production");
		expect((await h.post("/v1/register", JSON.stringify({ token, kind: "alert", env: "production" }))).status).toBe(429);
		const other = await h.app.request("/v1/register", { method: "POST", body: JSON.stringify({ token, kind: "alert", env: "production" }),
			headers: { "CF-Connecting-IP": "203.0.113.9" } });
		expect(other.status).toBe(200);
	});

	it("APNs dropping the token passes through as 410 and busy as 503", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		const body = sendBody(reg, 10, alertPayload);
		for (const [status, reason, want, field, value] of [
			[410, "Unregistered", 410, "reason", "Unregistered"],
			[400, "BadDeviceToken", 410, "reason", "BadDeviceToken"],
			[400, "DeviceTokenNotForTopic", 410, "reason", "DeviceTokenNotForTopic"],
			[429, "TooManyRequests", 503, "retryAfter", 60],
			[503, "ServiceUnavailable", 503, "retryAfter", 30],
			[403, "InvalidProviderToken", 503, "retryAfter", 1],
			[400, "BadExpirationDate", 502, "reason", "BadExpirationDate"],
		] as const) {
			h.apns.answer = () => [status, reason];
			h.now += 60_000;
			expect(await h.send(reg, body), `APNs ${status} ${reason}`).toEqual({ status: want, body: { [field]: value } });
		}
		h.apns.answer = () => {
			throw new Error("connection reset");
		};
		h.now += 60_000;
		expect(await h.send(reg, body)).toEqual({ status: 503, body: { retryAfter: 5 } });
	});

	it("a phone naming its bundle gets pushes on that topic", async () => {
		const h = await harness();
		const alert = await h.registerFor(devBundle, "alert");
		const activity = await h.registerFor(devBundle, "activity");
		expect((await h.send(alert, sendBody(alert, 10, alertPayload))).status).toBe(200);
		expect((await h.send(activity, sendBody(activity, 5, '{"aps":{"event":"update","content-state":{}}}'))).status).toBe(200);
		expect(h.apns.pushes.map((p) => p.headers.get("apns-topic"))).toEqual([devBundle, `${devBundle}.push-type.liveactivity`]);
	});

	it("a phone naming no bundle gets the first one", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		expect((await h.send(reg, sendBody(reg, 10, alertPayload))).status).toBe(200);
		expect(h.apns.pushes[0]!.headers.get("apns-topic")).toBe("dev.mingo.anywhere");
	});

	it("a handle sealed before bundles existed still pushes to the first bundle", async () => {
		const h = await harness();
		const old = await h.sealer.seal({ t: token, k: "alert", e: "production", x: Math.floor(h.now / 1000) + 3600 });
		const reg = { handle: old, secret: b64url(await h.sealer.secret(old)) };
		expect((await h.send(reg, sendBody(reg, 10, alertPayload))).status).toBe(200);
		expect(h.apns.pushes[0]!.headers.get("apns-topic")).toBe("dev.mingo.anywhere");
	});

	it("a bundle outside the list is refused at registration", async () => {
		const h = await harness();
		for (const bundle of ["com.example.app", "dev.mingo.anywhere.evil", "dev.mingo.anywhere.dev.notify", "DEV.MINGO.ANYWHERE", " dev.mingo.anywhere", "*", "dev.mingo"]) {
			const res = await h.post("/v1/register", JSON.stringify({ token, kind: "alert", env: "production", bundle }));
			expect(res.status, bundle).toBe(400);
		}
	});

	it("a send cannot choose its topic", async () => {
		const h = await harness();
		const reg = await h.register(token, "alert", "production");
		const body = sendBody(reg, 10, alertPayload).replace('"priority"', `"bundle":"${devBundle}","topic":"${devBundle}","priority"`);
		expect((await h.send(reg, body)).status).toBe(200);
		expect(h.apns.pushes[0]!.headers.get("apns-topic")).toBe("dev.mingo.anywhere");
	});

	it("a handle whose bundle left the list is gone", async () => {
		const h = await harness();
		const reg = await h.registerFor(devBundle, "alert");
		h.bundles.splice(1);
		expect(await h.send(reg, sendBody(reg, 10, alertPayload))).toEqual({ status: 410, body: { reason: "BadHandle" } });
		expect(h.apns.pushes).toHaveLength(0);
	});
});
