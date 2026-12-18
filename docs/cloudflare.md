# Cloudflare

How the public API is protected. `zoes-api` (`api.zoes.app`, `app.zoes.app`) and `zoes-push` (`push.zoes.app`) are Workers with no server behind them, on the `zoes.app` zone with their dev hosts.

## In the repo

The deploy workflows ship these; nothing to do in the dashboard.

| Limit | Where | Over it |
|---|---|---|
| 600 requests a minute per address, all of `zoes-api` but `/.well-known/jwks.json` | `REQUEST_LIMIT` in `packages/cloud/wrangler.jsonc` | 429 `rate_limited` |
| 30 new sign-in codes a minute per address | `DEVICE_CODE_LIMIT`, same file | 429 `rate_limited` |
| 10 wrong sign-in codes in 10 minutes, per address and per account | `code-tries.concern.ts` | 429 `too_many_tries` |
| 64 KB a request body | `packages/cloud/src/app.ts` | 413 `body_too_large` |
| Registers and sends, per address and per handle | `packages/pushrelay/src/limit.ts` | 429 `RateLimited` |

- `REQUEST_LIMIT` and `DEVICE_CODE_LIMIT` count per Cloudflare location and are approximate. If the limiter fails, requests go through. Their `namespace_id`s (1001 to 1022) are shared by the whole Cloudflare account, so no other Worker may use them.
- An IPv6 /64 counts as one address, except for the push relay's sends.
- `/.well-known/jwks.json` has no Worker limit: it answers from memory, and pocketd refuses devices when it can't read the keys. Cloudflare's DDoS protection is what covers it.
- A request that needs no data (unknown path, bad body, forged token) never opens a Postgres connection.

## In the dashboard

Set once per zone, by hand. `zoes.app` first.

1. **SSL/TLS → Edge Certificates → Minimum TLS Version: 1.2.** Check with `curl --tls-max 1.1 https://api.zoes.app/.well-known/jwks.json`: run it before the change too, since a curl that can't speak TLS 1.1 fails either way.
2. **Security → WAF → Rate limiting rules**, one rule that fits the Free plan (one rule, path only, 10 seconds):
   - Expression: `http.request.uri.path ne "/.well-known/jwks.json"`. The Free plan can't name a host, so it covers every host on the zone, push and dev included.
   - Same IP, 300 requests in 10 seconds, action Block, for 10 seconds.

   It stops a flood before it reaches a Worker, so blocked requests start none. It is looser than `REQUEST_LIMIT`, so real clients meet the Worker's JSON 429 first.
3. **Notifications:** turn on the HTTP DDoS attack alert, and a usage alert for Workers, where the plan offers them.
4. **API token** used by the deploy workflows: only what `wrangler deploy` needs on this account, never the global key.

Cloudflare's DDoS protection is always on for proxied hosts. Keep every record proxied (orange cloud).

## Never turn on for `zoes.app`

These answer with a browser challenge, which pocketd, the iPhone app and the deploy smoke test can't solve, so sign-in and push would stop working.

- **Bot Fight Mode.** WAF rules can't skip it.
- **Under Attack mode.**
- **Managed Challenge or JS Challenge** rules on `api.zoes.app` or `push.zoes.app`. Use Block instead.

On `zoes.dev` and `dl.zoes.dev` they would break `curl -fsSL https://zoes.dev/install.sh | sh` and downloads.

## Under attack

1. Find the source in **Security → Analytics**: address, ASN, country, path.
2. Add a **WAF custom rule** with action Block for it, as narrow as it can be.
3. If it comes from many addresses, lower the rate limiting rule's count. The limits in `wrangler.jsonc` take a deploy.

## Open risks

- Starting a sign-in is free, and its callback with a made-up code makes the Worker ask GitHub, Google or Apple about it. Only the request limit slows that.
- One account can report any number of machines; only the request limits slow it.
- The limits count addresses, so an attack from many networks meets only Cloudflare's own DDoS protection.
