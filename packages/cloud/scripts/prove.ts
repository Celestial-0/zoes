// Drives a running zoes-api (under `wrangler dev`, see prove.sh) through every flow PR 1 promises.
import { createLocalJWKSet, jwtVerify } from "jose";
import { pkceChallenge, randomSecret } from "../src/shared/secrets.ts";

const api = process.argv[2]!;
let failed = 0;

function check(what: string, ok: boolean, detail: unknown = "") {
	console.log(`${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : ` ${JSON.stringify(detail)}`}`);
	if (!ok) failed++;
}

async function call(method: string, url: string, init: { body?: unknown; form?: Record<string, string>; token?: string; cookie?: string } = {}) {
	const headers: Record<string, string> = {};
	let body: string | undefined;
	if (init.body !== undefined) {
		headers["Content-Type"] = "application/json";
		body = JSON.stringify(init.body);
	}
	if (init.form) {
		headers["Content-Type"] = "application/x-www-form-urlencoded";
		body = new URLSearchParams(init.form).toString();
	}
	if (init.token) headers.Authorization = `Bearer ${init.token}`;
	if (init.cookie) headers.Cookie = init.cookie;
	return fetch(new URL(url, api), { method, headers, body, redirect: "manual" });
}

function cookieFrom(res: Response, name: string): string | null {
	for (const c of res.headers.getSetCookie()) if (c.startsWith(`${name}=`)) return c.split(";")[0]!;
	return null;
}

/** Follows redirects by hand, carrying one cookie, until a Location leaves http(s) or a page answers. */
async function follow(url: string, cookie?: string): Promise<{ res: Response; location: string | null; cookies: string[] }> {
	const cookies: string[] = cookie ? [cookie] : [];
	let next = new URL(url, api).toString();
	for (let hop = 0; hop < 6; hop++) {
		const res = await call("GET", next, { cookie: cookies.join("; ") || undefined });
		for (const c of res.headers.getSetCookie()) cookies.push(c.split(";")[0]!);
		const location = res.headers.get("Location");
		if (res.status !== 302 || !location) return { res, location: null, cookies };
		const target = new URL(location, next);
		if (!target.protocol.startsWith("http")) return { res, location, cookies };
		next = target.toString();
	}
	throw new Error("too many redirects");
}

const jwks = createLocalJWKSet(await (await call("GET", "/.well-known/jwks.json")).json());
const verify = (token: string, audience: string) => jwtVerify(token, jwks, { issuer: new URL(api).origin, audience, algorithms: ["EdDSA"] });

async function access(refresh: string, audience: string) {
	const res = await call("POST", "/token", { body: { refresh_token: refresh, audience } });
	return { status: res.status, token: res.ok ? ((await res.json()) as { access_token: string }).access_token : "" };
}

const verifier = randomSecret();
const q = new URLSearchParams({ kind: "desktop", name: "Proof Mac", challenge: await pkceChallenge(verifier) });
const signIn = await follow(`/auth/github?${q}`);
const appLink = signIn.location ? new URL(signIn.location) : null;
check("app sign-in returns to zoes://auth with a code", appLink?.protocol === "zoes:" && appLink.host === "auth" && !!appLink.searchParams.get("code"), signIn.location);
const code = appLink?.searchParams.get("code") ?? "";

const exchanged = await call("POST", "/auth/exchange", { body: { code, code_verifier: verifier } });
const app = (await exchanged.json()) as { refresh_token: string; device_id: string };
check("exchange gives a refresh token and device id", exchanged.status === 200 && !!app.refresh_token && !!app.device_id, app);
check("a second exchange of the code is refused", (await call("POST", "/auth/exchange", { body: { code, code_verifier: verifier } })).status === 400);

const apiToken = await access(app.refresh_token, "api");
const apiVerified = await verify(apiToken.token, "api").catch((e) => String(e));
check(
	"access token for api verifies with jose, signed by the first key",
	typeof apiVerified === "object" && apiVerified.protectedHeader.kid === "proof-new" && apiVerified.payload.dev === app.device_id && apiVerified.payload.kind === "desktop",
	apiVerified,
);

const machine = { name: "proof-host", public_key: "pk-proof", addresses: ["100.64.1.2", "192.168.7.7"] };
check("PUT /machines binds the host", (await call("PUT", "/machines/proof-host-1", { token: apiToken.token, body: machine })).status === 204);
check("a repeated PUT /machines changes nothing", (await call("PUT", "/machines/proof-host-1", { token: apiToken.token, body: machine })).status === 204);
const listed = (await (await call("GET", "/machines", { token: apiToken.token })).json()) as { machines: { host_id: string; addresses: string[] }[] };
check("GET /machines round-trips the addresses", JSON.stringify(listed.machines.map((m) => [m.host_id, m.addresses])) === JSON.stringify([["proof-host-1", machine.addresses]]), listed);

const hostToken = await access(app.refresh_token, "proof-host-1");
const hostClaims = await verify(hostToken.token, "proof-host-1").then((r) => r.payload).catch((e) => String(e));
check("access token for the owned host verifies with jose", typeof hostClaims === "object" && hostClaims.aud === "proof-host-1", hostClaims);
check("a token for a host the account doesn't own is refused", (await access(app.refresh_token, "someone-elses-host")).status === 403);

const dcRes = await call("POST", "/device/code", { body: { kind: "desktop", name: "proof-server" } });
const dc = (await dcRes.json()) as { device_code: string; user_code: string; verification_uri: string };
check("POST /device/code gives a device code and user code", dcRes.status === 200 && /^[A-Z]{3}-[A-Z]{3}$/.test(dc.user_code), dc);
const poll = async () => {
	const res = await call("POST", "/device/token", { body: { device_code: dc.device_code } });
	return { status: res.status, body: (await res.json()) as { error?: string; refresh_token?: string; device_id?: string } };
};
check("polling before approval answers authorization_pending", (await poll()).body.error === "authorization_pending");

const browser = await follow(`${dc.verification_uri}?provider=github`);
const session = browser.cookies.find((c) => c.startsWith("zoes_session="));
check("/device signs the browser in through GitHub", browser.res.status === 200 && !!session, browser.cookies);
const pageRes = await call("GET", `/device?code=${dc.user_code}`, { cookie: session });
const page = await pageRes.text();
const csrf = /name="csrf" value="([^"]+)"/.exec(page)?.[1];
check("the page shows the pending device and a form", pageRes.status === 200 && page.includes("proof-server") && !!csrf, page.slice(0, 300));
check("the GET alone approved nothing", (await poll()).body.error === "authorization_pending");
check("POST /device approves", (await call("POST", "/device", { cookie: session, form: { user_code: dc.user_code, csrf: csrf ?? "" } })).status === 200);
const got = await poll();
check("polling after approval gives a refresh token", got.status === 200 && !!got.body.refresh_token, got);
check("polling again gives nothing", (await poll()).body.error === "invalid_grant");
const pocketd = { refresh_token: got.body.refresh_token ?? "", device_id: got.body.device_id ?? "" };
const pocketdToken = await access(pocketd.refresh_token, "api");
check("pocketd's refresh token works", pocketdToken.status === 200 && (await verify(pocketdToken.token, "api")).payload.dev === pocketd.device_id);

const raceVerifier = randomSecret();
const raceLink = await follow(`/auth/github?${new URLSearchParams({ kind: "phone", name: "Proof Phone", challenge: await pkceChallenge(raceVerifier) })}`);
const raceCode = raceLink.location ? new URL(raceLink.location).searchParams.get("code") ?? "" : "";
check("a wrong verifier leaves the code usable", (await call("POST", "/auth/exchange", { body: { code: raceCode, code_verifier: randomSecret() } })).status === 400);
const exchanges = await Promise.all(Array.from({ length: 10 }, () => call("POST", "/auth/exchange", { body: { code: raceCode, code_verifier: raceVerifier } })));
check("of 10 concurrent exchanges of one code, exactly one wins", exchanges.filter((r) => r.status === 200).length === 1, exchanges.map((r) => r.status));

const dc2 = (await (await call("POST", "/device/code", { body: { kind: "desktop", name: "proof-race" } })).json()) as { device_code: string; user_code: string; verification_uri_complete: string };
const landed = await follow(`${dc2.verification_uri_complete}&provider=github`);
const csrf2 = /name="csrf" value="([^"]+)"/.exec(await landed.res.text())?.[1];
check("the complete link leads through GitHub to that code's approval form", !!csrf2);
const session2 = landed.cookies.find((c) => c.startsWith("zoes_session="));
await call("POST", "/device", { cookie: session2, form: { user_code: dc2.user_code, csrf: csrf2 ?? "" } });
const polls = await Promise.all(Array.from({ length: 10 }, () => call("POST", "/device/token", { body: { device_code: dc2.device_code } })));
check("of 10 concurrent polls of an approved code, exactly one gets a token", polls.filter((r) => r.status === 200).length === 1, polls.map((r) => r.status));

const dc3 = (await (await call("POST", "/device/code", { body: { kind: "desktop", name: "proof-revoke" } })).json()) as { device_code: string; user_code: string; verification_uri_complete: string };
const landed3 = await follow(`${dc3.verification_uri_complete}&provider=github`);
const csrf3 = /name="csrf" value="([^"]+)"/.exec(await landed3.res.text())?.[1] ?? "";
await call("POST", "/device", { cookie: landed3.cookies.find((c) => c.startsWith("zoes_session=")), form: { user_code: dc3.user_code, csrf: csrf3 } });
const doomed = (await (await call("POST", "/device/token", { body: { device_code: dc3.device_code } })).json()) as { refresh_token: string; device_id: string };
const doomedToken = (await access(doomed.refresh_token, "api")).token;
const reports = Array.from({ length: 30 }, (_, i) => call("PUT", `/machines/race-${i}`, { token: doomedToken, body: { ...machine, name: `race-${i}` } }));
const revoke = call("DELETE", `/devices/${doomed.device_id}`, { token: apiToken.token });
await Promise.all([...reports, revoke]);
const afterRace = (await (await call("GET", "/machines", { token: apiToken.token })).json()) as { machines: { host_id: string }[] };
const stale = afterRace.machines.filter((m) => m.host_id.startsWith("race-")).length;
check("no machine outlives a sign-out that raced its reports", stale === 0, `${stale} stale`);

const relayHosts = Array.from({ length: 6 }, (_, i) => `relay-${i}`);
for (const h of relayHosts) await call("PUT", `/machines/${h}`, { token: apiToken.token, body: { ...machine, name: h } });
const takes = await Promise.all(relayHosts.map((h) => call("PUT", `/machines/${h}/route`, { token: apiToken.token, body: { route: "relay" } })));
check("of 6 concurrent requests for 2 relay slots, exactly 2 win and 4 get relay_full", takes.filter((r) => r.status === 200).length === 2 && takes.filter((r) => r.status === 409).length === 4, takes.map((r) => r.status));
type Listed = { machines: { host_id: string; route: string | null }[]; relay: { used: number; limit: number } };
const relayState = (await (await call("GET", "/machines", { token: apiToken.token })).json()) as Listed;
const holders = relayState.machines.filter((m) => m.route === "relay").map((m) => m.host_id);
check("exactly two machines hold the slots", relayState.relay.used === 2 && relayState.relay.limit === 2 && holders.length === 2, relayState);
const idle = relayHosts.find((h) => !holders.includes(h))!;
const moved = await call("PUT", `/machines/${idle}/route`, { token: apiToken.token, body: { route: "relay", from: holders[0] } });
const afterMove = (await moved.json()) as Listed;
check("a move hands one machine's slot to another in one step", moved.status === 200 && afterMove.relay.used === 2 && afterMove.machines.find((m) => m.host_id === holders[0])?.route === null && afterMove.machines.find((m) => m.host_id === idle)?.route === "relay", afterMove);

async function desktopDevice(name: string) {
	const code = (await (await call("POST", "/device/code", { body: { kind: "desktop", name } })).json()) as { device_code: string; user_code: string; verification_uri_complete: string };
	const landed = await follow(`${code.verification_uri_complete}&provider=github`);
	const csrf = /name="csrf" value="([^"]+)"/.exec(await landed.res.text())?.[1] ?? "";
	await call("POST", "/device", { cookie: landed.cookies.find((c) => c.startsWith("zoes_session=")), form: { user_code: code.user_code, csrf } });
	const got = (await (await call("POST", "/device/token", { body: { device_code: code.device_code } })).json()) as { refresh_token: string; device_id: string };
	return { id: got.device_id, token: (await access(got.refresh_token, "api")).token };
}
for (const h of relayHosts) await call("PUT", `/machines/${h}/route`, { token: apiToken.token, body: { route: "network" } });
const statuses: number[] = [];
for (let round = 0; round < 12; round++) {
	const reporter = await desktopDevice(`proof-lock-${round}`);
	const hosts = [0, 1, 2].map((i) => `lock-${round}-${i}`);
	for (const h of hosts) await call("PUT", `/machines/${h}`, { token: reporter.token, body: { ...machine, name: h } });
	await call("PUT", `/machines/${hosts[0]}/route`, { token: apiToken.token, body: { route: "relay" } });
	const raced = await Promise.all([
		call("DELETE", `/devices/${reporter.id}`, { token: apiToken.token }),
		...hosts.slice(1).map((h) => call("PUT", `/machines/${h}/route`, { token: apiToken.token, body: { route: "relay", from: hosts[0] } })),
	]);
	statuses.push(...raced.map((r) => r.status));
}
check("sign-outs racing route changes on the same machines never fail with a server error", statuses.every((s) => s < 500), [...new Set(statuses)]);

const burst = await Promise.all(Array.from({ length: 20 }, (_, i) => access(i % 2 ? pocketd.refresh_token : app.refresh_token, "api")));
check("20 concurrent /token requests all succeed", burst.every((r) => r.status === 200), burst.map((r) => r.status));
check("every concurrent token verifies with jose", (await Promise.all(burst.map((r) => verify(r.token, "api").then(() => true, () => false)))).every(Boolean));

const otherHost = new URL(api);
otherHost.hostname = "localhost";
const minted = await call("POST", new URL("/token", otherHost).toString(), { body: { refresh_token: app.refresh_token, audience: "api" } });
const mintedToken = minted.ok ? ((await minted.json()) as { access_token: string }).access_token : "";
check("a token minted on a second host carries the api origin as issuer", await verify(mintedToken, "api").then(() => true, () => false), minted.status);
check("the api accepts it on both hosts", (await call("GET", "/devices", { token: mintedToken })).status === 200 && (await call("GET", new URL("/devices", otherHost).toString(), { token: mintedToken })).status === 200);

const devices = (await (await call("GET", "/devices", { token: apiToken.token })).json()) as { devices: { id: string }[] };
check("GET /devices lists the four live devices", devices.devices.length === 4, devices);
check("DELETE /devices/:id signs pocketd out", (await call("DELETE", `/devices/${pocketd.device_id}`, { token: apiToken.token })).status === 204);
check("the signed-out device's refresh is refused", (await access(pocketd.refresh_token, "api")).status === 401);
check("the signed-out device's live access token is refused by the api", (await call("GET", "/devices", { token: pocketdToken.token })).status === 401);
check("the app still refreshes", (await access(app.refresh_token, "api")).status === 200);

function readForm(html: string): { action: string; fields: Record<string, string> } | null {
	const action = /<form method="post" action="([^"]+)"/.exec(html)?.[1];
	if (!action) return null;
	const unescape = (v: string) => v.replace(/&quot;/g, '"').replace(/&amp;/g, "&");
	const fields = Object.fromEntries([...html.matchAll(/<input type="hidden" name="([^"]+)" value="([^"]*)">/g)].map((m) => [m[1]!, unescape(m[2]!)]));
	return { action: unescape(action), fields };
}

async function through(path: string, cookie?: string) {
	const reached = await follow(path, cookie);
	const form = reached.location ? null : readForm(await reached.res.text());
	if (!form) return { ...reached, form: null, posted: null as Response | null };
	const posted = await call("POST", form.action, { form: form.fields, cookie: reached.cookies.join("; ") || undefined });
	return { ...reached, form, posted };
}

async function appSignIn(provider: "google" | "apple") {
	const verifier = randomSecret();
	const q = new URLSearchParams({ kind: "desktop", name: `Proof ${provider}`, challenge: await pkceChallenge(verifier) });
	const done = await through(`/auth/${provider}?${q}`);
	const location = done.posted ? done.posted.headers.get("Location") : done.location;
	const code = location?.startsWith("zoes://auth?") ? new URL(location).searchParams.get("code") ?? "" : "";
	const exchanged = await call("POST", "/auth/exchange", { body: { code, code_verifier: verifier } });
	const tokens = exchanged.ok ? ((await exchanged.json()) as { refresh_token: string; device_id: string }) : null;
	const subject = tokens ? ((await verify((await access(tokens.refresh_token, "api")).token, "api")).payload.sub as string) : "";
	return { ...done, location, code, tokens, subject };
}

const google1 = await appSignIn("google");
check("Google app sign-in returns to zoes://auth with a code", !!google1.code, google1.location);
check("the Google code exchanges for a device", !!google1.tokens, google1.tokens);
const google2 = await appSignIn("google");
check("a second Google sign-in is the same account", !!google1.subject && google1.subject === google2.subject, [google1.subject, google2.subject]);

const apple1 = await appSignIn("apple");
check("Apple answers with a form_post form that carries the first sign-in's user field", !!apple1.form?.fields.code && !!apple1.form.fields.user, apple1.form);
check("Apple app sign-in returns to zoes://auth with a code", !!apple1.code && apple1.posted?.status === 303, apple1.location);
check("the Apple code exchanges for a device", !!apple1.tokens, apple1.tokens);
const apple2 = await appSignIn("apple");
check("a second Apple sign-in carries no user field and is the same account", !!apple2.form && !apple2.form.fields.user && apple1.subject === apple2.subject, apple2.form);
const replay = apple1.form ? await call("POST", apple1.form.action, { form: apple1.form.fields }) : null;
check("replaying Apple's callback form is refused", replay?.status === 400, replay?.status);
check("GitHub, Google and Apple are three accounts", new Set([typeof apiVerified === "object" ? apiVerified.payload.sub : "", google1.subject, apple1.subject]).size === 3, [google1.subject, apple1.subject]);

const appleStart = await call("GET", "/device?provider=apple");
const appleNonce = appleStart.headers.getSetCookie().find((c) => c.startsWith("zoes_oauth=")) ?? "";
check("Apple's nonce cookie is SameSite=None, Secure and scoped to its callback", /Path=\/auth\/apple\/callback/.test(appleNonce) && /SameSite=None/.test(appleNonce) && /Secure/.test(appleNonce), appleNonce);
const googleStart = await call("GET", "/device?provider=google");
check("Google's nonce cookie stays SameSite=Lax", /SameSite=Lax/.test(googleStart.headers.getSetCookie().find((c) => c.startsWith("zoes_oauth=")) ?? ""));
const chooser = await (await call("GET", "/device?code=BCD-FGH")).text();
check("/device offers the three providers", ["github", "google", "apple"].every((p) => chooser.includes(`href="/device?provider=${p}&code=BCD-FGH"`)), chooser.slice(-300));

const dc4 = (await (await call("POST", "/device/code", { body: { kind: "desktop", name: "proof-apple-server" } })).json()) as { device_code: string; user_code: string };
const webApple = await through(`/device?provider=apple&code=${dc4.user_code}`);
const webSession = webApple.posted ? cookieFrom(webApple.posted, "zoes_session") : null;
const webLanding = webApple.posted?.headers.get("Location") ?? "";
check("the Apple form post signs the /device browser in, carrying the nonce cookie", webApple.posted?.status === 303 && !!webSession && webLanding.startsWith("/device?code="), [webApple.posted?.status, webLanding]);
const webPage = await (await call("GET", webLanding, { cookie: webSession ?? undefined })).text();
const webCsrf = /name="csrf" value="([^"]+)"/.exec(webPage)?.[1] ?? "";
check("the page names the Apple account by the name Apple gave on its first sign-in", webPage.includes("Signed in as <strong>Ada Lovelace</strong>") && !!webCsrf, webPage.slice(0, 300));
const webPoll = () => call("POST", "/device/token", { body: { device_code: dc4.device_code } });
const bare = await follow("/device?provider=apple");
const bareForm = readForm(await bare.res.text());
check("an Apple callback without the nonce cookie is refused", !!bareForm && (await call("POST", bareForm.action, { form: bareForm.fields })).status === 400);
check("the same callback with the cookie signs in", !!bareForm && (await call("POST", bareForm.action, { form: bareForm.fields, cookie: bare.cookies.join("; ") })).status === 303);
check("approving without the CSRF token is refused", (await call("POST", "/device", { cookie: webSession ?? undefined, form: { user_code: dc4.user_code } })).status === 403);
check("approving with it works and pocketd gets its token", (await call("POST", "/device", { cookie: webSession ?? undefined, form: { user_code: dc4.user_code, csrf: webCsrf } })).status === 200 && (await webPoll()).status === 200);

const unknownPath = await call("GET", "/wp-login.php");
check("an unknown path answers 404 with the security headers", unknownPath.status === 404 && unknownPath.headers.get("X-Content-Type-Options") === "nosniff" && unknownPath.headers.has("Strict-Transport-Security"));
const postToken = (init: object) => fetch(new URL("/token", api), { method: "POST", headers: { "Content-Type": "application/json" }, ...init });
check("a body over 64 KB is refused", (await postToken({ body: " ".repeat(65 * 1024) })).status === 413);
const streamed = (text: string) =>
	new ReadableStream({
		start(c) {
			c.enqueue(new TextEncoder().encode(text));
			c.close();
		},
	});
check("so is one sent in chunks, with no length", (await postToken({ body: streamed(" ".repeat(65 * 1024)), duplex: "half" })).status === 413);
const chunkedToken = await postToken({ body: streamed(JSON.stringify({ refresh_token: app.refresh_token, audience: "api" })), duplex: "half" });
check("a small body sent in chunks still works", chunkedToken.status === 200, chunkedToken.status);
const CODES_PER_MINUTE = 30;
const overTwoWindows = 2 * CODES_PER_MINUTE + 10;
const flood = await Promise.all(Array.from({ length: overTwoWindows }, () => call("POST", "/device/code", { body: { kind: "desktop", name: "flood" } })));
const refused = flood.filter((r) => r.status === 429);
check("a flood of new device codes is refused", refused.length > 0 && refused.length < overTwoWindows && (await refused[0]!.text()) === '{"error":"rate_limited"}', flood.map((r) => r.status));
check("which leaves refreshing alone", (await access(app.refresh_token, "api")).status === 200);

console.log(failed ? `${failed} checks failed` : "every check passed");
process.exit(failed ? 1 : 0);
