import type { Db } from "../infra/database/db.ts";
import type { IdentityProvider, ProviderName } from "../externals/identity-provider/identity-provider.ts";
import type { AppScheme } from "./app-scheme.ts";
import type { SigningKeys } from "./jwt.ts";
import type { Sealer } from "./secrets.ts";

/** A Workers `ratelimits` binding. */
export interface RateLimiter {
	limit(options: { key: string }): Promise<{ success: boolean }>;
}

export interface Deps {
	db: Db;
	now: () => Date;
	providers: Partial<Record<ProviderName, IdentityProvider>>;
	keys: SigningKeys;
	sealer: Sealer;
	/** The scheme an app sign-in returns to, `zoes` or `zoes-dev`. */
	appScheme: AppScheme;
	/** Where people open the sign-in pages, such as `https://app.zoes.app`; the api's own origin when unset. */
	webOrigin?: string;
	/** The issuer access tokens carry, such as `https://api.zoes.app`, whichever host a request came in on; the request's origin when unset. */
	apiOrigin?: string;
	requestLimit?: RateLimiter;
	/** `POST /device/code` writes a row for anyone who asks. */
	deviceCodeLimit?: RateLimiter;
}
