# pushrelay

The push relay for Zoes ([ADR 0007](../../docs/adr/0007-native-ios-app.md), [protocol](../../docs/mobile/protocol.md)), a Cloudflare Worker. It holds the app's APNs key so pocketd never does, and pushes only to handles a phone sealed itself. It stores no tokens: a handle carries its token sealed under `SEAL_KEY`, and only rate buckets are kept, one Durable Object each.

| Env | Worker | Host |
|---|---|---|
| dev | `zoes-push-dev` | `https://push-dev.zoes.app` |
| production | `zoes-push` | `https://push.zoes.app` |

Dev builds of pocketd and Debug/Dev builds of the iPhone app use dev; release builds use production. A handle opens only on the relay that sealed it.

## Routes

- `POST /v1/register {"token","kind":"alert"|"activity"|"start","env","bundle"?}` → `{"expiresAt","handle","secret"}`. `bundle` is the app's bundle id, one of `BUNDLE_IDS` (400 otherwise); none means the first. It is sealed into the handle, so a send can never pick its topic. Handles open for 30 days; the phone registers again on every hello.
- `POST /v1/send` with `X-Anywhere-Timestamp` and `X-Anywhere-Signature: b64url(HMAC-SHA256(secret, ts + "." + body))`, body `{"handle","priority","expiration"?,"collapseId"?,"payload"}`.
  Checks, in order: timestamp within 300 s (401), a body that parses (400), signature (401, constant time), the handle opens and hasn't expired (410), payload ≤ 4096 bytes (413), payload fits the kind (400: `aps.event` update/end only on activity handles, start with an alert only on start handles, no `content-available` or critical sound), priority 5 or 10 and collapse id ≤ 64 bytes (400), then rate limits (429 `{"reason":"RateLimited","resetsAt"}`).
  APNs answers map to `200 {"apnsId"}`, `410 {"reason"}` when the token is gone (410, `BadDeviceToken`, `DeviceTokenNotForTopic`), `503 {"retryAfter"}` when APNs is busy (429, 5xx, a provider token it refused) and `502 {"reason"}` for anything else.
- `GET /healthz`.

Replies are the Go relay's to the byte (sorted keys, a trailing newline), and the payload reaches APNs as its own bytes with the whitespace taken out. `test/go-vectors.json` holds a handle, secret, signature and JWT the Go relay made before it was removed; the tests open, derive and verify them.

Rate limits per handle: alert 120/h (burst 10), activity 900/h (burst 30), start 12/h (burst 3). Per address (`CF-Connecting-IP`): 3600 sends/h (burst 120), 120 registers/h (burst 20, an IPv6 /64 counting as one address). A bucket is forgotten once it is full again.

The topic is the handle's bundle id for alert handles and `<bundle id>.push-type.liveactivity` for activity and start handles. A handle sealed before bundles were named pushes to the first bundle; one whose bundle left `BUNDLE_IDS` answers 410. Only alert pushes carry `apns-collapse-id`. The JWT is ES256 (WebCrypto's raw r‖s), cached for 40 minutes per isolate; Apple wants a new one every 20 to 60. APNs speaks only HTTP/2, which Workers' `fetch` does.

Logs hold the kind, status, size and `apns-id` of each send, never a payload.

## Config

| | |
|---|---|
| `APNS_KEY_P8` | secret: the text of the `.p8` Apple issued |
| `APNS_KEY_ID`, `APNS_TEAM_ID` | secrets: the key's id and the team's |
| `SEAL_KEY`, `MAC_KEY` | secrets: base64 of 32 random bytes each (`openssl rand -base64 32`), one pair per environment. Changing either invalidates every handle |
| `BUNDLE_IDS` | var in `wrangler.jsonc`: comma-separated bundle ids the relay pushes to, the first the default. Falls back to `BUNDLE_ID`, then `dev.mingo.anywhere` |

The secrets live in 1Password, vault Zoes, items "Zoes Push relay · dev keys" and "Zoes Push relay · prod keys". Set one with `op read --no-newline "op://Zoes/Zoes Push relay · dev keys/SEAL_KEY" | wrangler secret put SEAL_KEY --env dev`.

## Run

```sh
pnpm test
pnpm typecheck
wrangler deploy --env dev        # CI does this on a push to dev; production by hand from main or a push-v* tag
node scripts/smoke.ts https://push-dev.zoes.app
```

The smoke test registers a made-up token and sends to it, so APNs answers `BadDeviceToken` (410): proof the key, JWT and route work. It also checks a bad signature and a stale timestamp are refused.

Point a pocketd at another relay with `pocketd config set push.relay https://<host>`.
