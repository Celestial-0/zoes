// From packages/ios/NotificationService/NotificationService.swift, ZoesKit PushSupport/Notice.swift and packages/pocketd/internal/push/notice.go.
import { esc } from "./base.js";

/** notice.go `Ask`: "Wants to run pnpm test". `verb` is run, read, edit, write, search, start or use. */
export const askLine = (verb, what) => `Wants to ${verb} ${what}`.trim();

/**
 * The iPhone banner a push opens to: the session's title, its place ("project · worktree", or the project), then the line
 * (the ask for Needs you, the reply's first paragraph for Done, else the status word). Sits inside `phone()`'s screen.
 * @example pushBanner({ title: "Fix stale terminal reveal", place: "app-android", line: askLine("run", "pnpm test --filter app-android") })
 */
export const pushBanner = ({ title, place = "", line = "", when = "now", leaving = false, interactive = false } = {}) =>
	`<div class="z-ui z-push${leaving ? " z-leaving" : ""}" role="${interactive ? "button" : "status"}"><img class="z-push-app" src="/assets/icon.png" alt="" width="38" height="38"><div class="z-push-text"><div class="z-push-head"><b class="z-truncate">${esc(title)}</b><span>${esc(when)}</span></div>${
		place ? `<b class="z-push-sub z-truncate">${esc(place)}</b>` : ""
	}<span class="z-push-line">${esc(line)}</span></div></div>`;
