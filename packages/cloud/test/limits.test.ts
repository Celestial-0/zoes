import { afterEach, describe, expect, it, vi } from "vitest";
import { clientNetwork } from "../src/routers/shared/client-network.ts";
import type { RateLimiter } from "../src/shared/deps.ts";
import worker from "../src/worker.ts";
import { privateJwk, world } from "./harness.ts";

function limiter(limit: number): RateLimiter & { keys: string[] } {
	const keys: string[] = [];
	return {
		keys,
		async limit({ key }) {
			keys.push(key);
			return { success: keys.filter((k) => k === key).length <= limit };
		},
	};
}

const startCode = { body: { kind: "desktop", name: "server" } };

describe("rate limits", () => {
	afterEach(() => vi.restoreAllMocks());

	it("answers 429 rate_limited past the limit, and still serves another address", async () => {
		const w = await world({ requestLimit: limiter(2) });
		for (let i = 0; i < 2; i++) expect((await w.call("GET", "/machines", { ip: "203.0.113.7" })).status).toBe(401);
		const refused = await w.call("GET", "/machines", { ip: "203.0.113.7" });
		expect(refused.status).toBe(429);
		expect(await refused.json()).toEqual({ error: "rate_limited" });
		expect((await w.call("GET", "/machines", { ip: "203.0.113.8" })).status).toBe(401);
	});

	it("counts new device codes on their own, and not the polls that follow them", async () => {
		const deviceCodeLimit = limiter(1);
		const w = await world({ deviceCodeLimit });
		const first = await w.call("POST", "/device/code", { ...startCode, ip: "203.0.113.7" });
		const { device_code } = (await first.json()) as { device_code: string };
		expect((await w.call("POST", "/device/code", { ...startCode, ip: "203.0.113.7" })).status).toBe(429);
		const poll = await w.call("POST", "/device/token", { body: { device_code }, ip: "203.0.113.7" });
		expect(await poll.json()).toEqual({ error: "authorization_pending" });
		expect(deviceCodeLimit.keys).toHaveLength(2);
	});

	it("lets requests through when the limiter fails", async () => {
		vi.spyOn(console, "error").mockImplementation(() => {});
		const w = await world({ requestLimit: { limit: () => Promise.reject(new Error("down")) } });
		expect((await w.call("POST", "/device/code", { ...startCode, ip: "203.0.113.7" })).status).toBe(200);
	});

	it("counts an IPv6 /64 as one client", async () => {
		const w = await world({ requestLimit: limiter(1) });
		expect((await w.call("GET", "/machines", { ip: "2001:db8:1:2::1" })).status).toBe(401);
		expect((await w.call("GET", "/machines", { ip: "2001:db8:1:2:ffff::9" })).status).toBe(429);
		expect((await w.call("GET", "/machines", { ip: "2001:db8:1:3::1" })).status).toBe(401);
	});

	it("counts wrong device codes per IPv6 /64, so changing address gives no more tries", async () => {
		const w = await world();
		const cookie = await w.browserSession(w.github.add("ana", 1));
		const other = await w.browserSession(w.github.add("bo", 2));
		for (let i = 1; i <= 10; i++) expect((await w.approvalForm(cookie, "BBB-BBB", `2001:db8:1:2::${i}`)).status).toBe(404);
		expect((await w.approvalForm(other, "BBB-BBB", "2001:db8:1:2::99")).status).toBe(429);
	});
});

describe("client networks", () => {
	it.each([
		["203.0.113.7", "203.0.113.7"],
		["2001:db8:1:2:3:4:5:6", "2001:db8:1:2::/64"],
		["2001:0DB8:0001:0002::1", "2001:db8:1:2::/64"],
		["2001:db8::1", "2001:db8:0:0::/64"],
		["::1", "0:0:0:0::/64"],
		["fe80::", "fe80:0:0:0::/64"],
	])("%s is %s", (ip, network) => expect(clientNetwork(ip)).toBe(network));

	it("has none without an address", () => expect(clientNetwork(undefined)).toBeNull());
});

describe("request bodies", () => {
	const padded = (bytes: number) => {
		const json = JSON.stringify({ kind: "desktop", name: "server" });
		return json + " ".repeat(bytes - json.length);
	};
	const send = (w: Awaited<ReturnType<typeof world>>, body: string) => w.call("POST", "/device/code", { raw: { body, contentType: "application/json" } });

	it("takes 64 KB and refuses one byte more", async () => {
		const w = await world();
		expect((await send(w, padded(64 * 1024))).status).toBe(200);
		const refused = await send(w, padded(64 * 1024 + 1));
		expect(refused.status).toBe(413);
		expect(await refused.json()).toEqual({ error: "body_too_large" });
	});
});

describe("response headers", () => {
	it("are on answers, pages and refusals alike", async () => {
		const w = await world();
		for (const path of ["/machines", "/device", "/nope"]) {
			const { headers } = await w.call("GET", path);
			expect(headers.get("X-Content-Type-Options")).toBe("nosniff");
			expect(headers.get("Strict-Transport-Security")).toBe("max-age=31536000");
		}
	});
});

describe("the worker", () => {
	it("refuses without Postgres what never needed it", async () => {
		const env = {
			HYPERDRIVE: { connectionString: "postgres://nobody@127.0.0.1:1/none" },
			SIGNING_KEYS: JSON.stringify([await privateJwk("k1")]),
			STATE_KEY: "test-state-key",
			APP_SCHEME: "zoes",
		};
		const fetch = (path: string, init?: RequestInit) => worker.fetch(new Request(`https://api.test${path}`, init), env, { waitUntil() {} });
		expect((await fetch("/wp-login.php")).status).toBe(404);
		expect((await fetch("/machines", { headers: { Authorization: "Bearer forged" } })).status).toBe(401);
		expect((await fetch("/token", { method: "POST", body: "{", headers: { "Content-Type": "application/json" } })).status).toBe(400);
		await expect(fetch("/device/code", { method: "POST", body: JSON.stringify(startCode.body), headers: { "Content-Type": "application/json" } })).rejects.toThrow();
	});
});
