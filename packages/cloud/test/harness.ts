import { PGlite } from "@electric-sql/pglite";
import { afterEach } from "vitest";
import { drizzle } from "drizzle-orm/pglite";
import { migrate } from "drizzle-orm/pglite/migrator";
import { createApp } from "../src/app.ts";
import { apple } from "../src/externals/apple/apple.ts";
import { type GitHub, type GitHubUser, gitHubProvider } from "../src/externals/github/github.ts";
import { google } from "../src/externals/google/google.ts";
import type { ProviderName } from "../src/externals/identity-provider/identity-provider.ts";
import { type AppScheme } from "../src/shared/app-scheme.ts";
import type { RateLimiter } from "../src/shared/deps.ts";
import { loadSigningKeys } from "../src/shared/jwt.ts";
import { b64url, pkceChallenge, randomSecret, sealer } from "../src/shared/secrets.ts";
import { migrationsFolder } from "../scripts/migrate.ts";
import { APPLE, applePrivateKeyPem, GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET, StubIdp } from "./stub-idp.ts";

export const BASE = "https://api.test";
export const STATE_KEY = "test-state-key";

let migrated: Promise<PGlite> | undefined;

export async function migratedDatabase(): Promise<PGlite> {
	const pg = new PGlite();
	await migrate(drizzle(pg), { migrationsFolder });
	return pg;
}

const open: PGlite[] = [];

// Each clone holds a whole Postgres in memory; left open, a run grows past what a CI runner has.
afterEach(async () => {
	await Promise.all(open.splice(0).map((pg) => pg.close()));
});

async function freshDatabase() {
	migrated ??= migratedDatabase();
	const pg = (await (await migrated).clone()) as PGlite;
	open.push(pg);
	return pg;
}

export async function privateJwk(kid: string): Promise<JsonWebKey & { kid: string }> {
	const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
	return { ...(await crypto.subtle.exportKey("jwk", pair.privateKey)), kid };
}

/** Stands in for GitHub: the OAuth `code` names the GitHub user who signed in. */
export class StubGitHub implements GitHub {
	readonly users = new Map<string, GitHubUser>();
	add(login: string, id: number, email: string | null = `${login}@example.com`): string {
		this.users.set(login, { id, login, email });
		return login;
	}
	authorizeUrl(redirectUri: string, state: string, selectAccount?: boolean): string {
		const q = new URLSearchParams({ redirect_uri: redirectUri, state });
		if (selectAccount) q.set("prompt", "select_account");
		return `https://github.test/login/oauth/authorize?${q}`;
	}
	async exchange(code: string): Promise<string | null> {
		return this.users.has(code) ? `token-${code}` : null;
	}
	async user(token: string): Promise<GitHubUser> {
		return this.users.get(token.replace(/^token-/, ""))!;
	}
}

export interface Call {
	body?: unknown;
	raw?: { body: string; contentType?: string };
	form?: Record<string, string>;
	token?: string;
	cookie?: string;
	ip?: string;
	base?: string;
}

export type World = Awaited<ReturnType<typeof world>>;

export async function world(opts: { keys?: (JsonWebKey & { kid: string })[]; providers?: Exclude<ProviderName, "github">[]; github?: boolean; appScheme?: AppScheme; webOrigin?: string; apiOrigin?: string; requestLimit?: RateLimiter; deviceCodeLimit?: RateLimiter } = {}) {
	const pg = await freshDatabase();
	const clock = { t: new Date("2026-12-02T08:00:00Z") };
	const github = new StubGitHub();
	const jwks = opts.keys ?? [await privateJwk("k1")];
	const now = () => clock.t;
	const idp = { google: new StubIdp("google", now, `${BASE}/auth/google/callback`), apple: new StubIdp("apple", now, `${BASE}/auth/apple/callback`) };
	const enabled = opts.providers ?? [];
	const app = createApp({
		db: drizzle(pg),
		now,
		providers: {
			github: opts.github === false ? undefined : gitHubProvider(github),
			google: enabled.includes("google") ? google({ clientId: GOOGLE_CLIENT_ID, clientSecret: GOOGLE_CLIENT_SECRET, now, fetch: idp.google.fetch }) : undefined,
			apple: enabled.includes("apple") ? apple({ ...APPLE, privateKey: await applePrivateKeyPem(), now, fetch: idp.apple.fetch }) : undefined,
		},
		keys: loadSigningKeys(JSON.stringify(jwks)),
		sealer: await sealer(STATE_KEY),
		appScheme: opts.appScheme ?? "zoes",
		webOrigin: opts.webOrigin,
		apiOrigin: opts.apiOrigin,
		requestLimit: opts.requestLimit,
		deviceCodeLimit: opts.deviceCodeLimit,
	});

	async function call(method: string, path: string, c: Call = {}): Promise<Response> {
		const headers = new Headers();
		let body: BodyInit | undefined;
		if (c.body !== undefined) {
			headers.set("Content-Type", "application/json");
			body = JSON.stringify(c.body);
		}
		if (c.form) {
			headers.set("Content-Type", "application/x-www-form-urlencoded");
			body = new URLSearchParams(c.form).toString();
		}
		if (c.raw) {
			if (c.raw.contentType) headers.set("Content-Type", c.raw.contentType);
			body = c.raw.body;
		}
		if (c.token) headers.set("Authorization", `Bearer ${c.token}`);
		if (c.cookie) headers.set("Cookie", c.cookie);
		if (c.ip) headers.set("CF-Connecting-IP", c.ip);
		return app.request((c.base ?? BASE) + path, { method, headers, body });
	}

	function advance(seconds: number) {
		clock.t = new Date(clock.t.getTime() + seconds * 1000);
	}

	/** Runs the app sign-in up to the app link `<scheme>://auth`, returning the one-time code and the verifier that goes with it. */
	async function appCode(login: string, kind = "desktop", name = "Mac") {
		const verifier = randomSecret();
		const q = new URLSearchParams({ kind, name, challenge: await pkceChallenge(verifier) });
		const start = await call("GET", `/auth/github?${q}`);
		const state = new URL(start.headers.get("Location")!).searchParams.get("state")!;
		const back = await call("GET", `/auth/github/callback?${new URLSearchParams({ code: login, state })}`);
		const location = back.headers.get("Location")!;
		return { verifier, location, code: new URL(location).searchParams.get("code")! };
	}

	async function signIn(login: string, kind = "desktop", name = "Mac"): Promise<{ refresh: string; deviceId: string }> {
		const { code, verifier } = await appCode(login, kind, name);
		const res = await call("POST", "/auth/exchange", { body: { code, code_verifier: verifier } });
		const body = (await res.json()) as { refresh_token: string; device_id: string };
		return { refresh: body.refresh_token, deviceId: body.device_id };
	}

	async function access(refresh: string, audience = "api"): Promise<string> {
		const res = await call("POST", "/token", { body: { refresh_token: refresh, audience } });
		if (res.status !== 200) throw new Error(`token ${res.status} ${await res.text()}`);
		return ((await res.json()) as { access_token: string }).access_token;
	}

	/** Signs in to the `/device` page in a browser and returns its session cookie. */
	async function browserSession(login: string): Promise<string> {
		const start = await call("GET", "/device");
		const nonce = /zoes_oauth=([^;]+)/.exec(start.headers.get("Set-Cookie") ?? "")![1];
		const state = new URL(start.headers.get("Location")!).searchParams.get("state")!;
		const back = await call("GET", `/auth/github/callback?${new URLSearchParams({ code: login, state })}`, { cookie: `zoes_oauth=${nonce}` });
		return /zoes_session=([^;]+)/.exec(back.headers.get("Set-Cookie") ?? "")![0];
	}

	async function approvalForm(cookie: string, userCode: string, ip?: string): Promise<{ status: number; html: string; csrf: string | undefined }> {
		const res = await call("GET", `/device?code=${encodeURIComponent(userCode)}`, { cookie, ip });
		const html = await res.text();
		return { status: res.status, html, csrf: /name="csrf" value="([^"]+)"/.exec(html)?.[1] };
	}

	async function deviceCode(name = "server") {
		const res = await call("POST", "/device/code", { body: { kind: "desktop", name } });
		return (await res.json()) as { device_code: string; user_code: string; verification_uri: string; interval: number; expires_in: number };
	}

	async function putMachine(token: string, hostId: string, body: unknown = { name: "studio", public_key: "pk-1", addresses: ["100.64.0.1", "192.168.1.5"] }) {
		return call("PUT", `/machines/${hostId}`, { token, body });
	}

	return { pg, clock, github, idp, jwks, call, advance, appCode, signIn, access, browserSession, approvalForm, deviceCode, putMachine };
}

export function forge(header: object, claims: object, signature = ""): string {
	const enc = (v: object) => b64url(new TextEncoder().encode(JSON.stringify(v)));
	return `${enc(header)}.${enc(claims)}.${signature}`;
}
