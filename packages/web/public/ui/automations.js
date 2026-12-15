// From crates/pocket/src/automations/{card,glyph,overview,logic,parts}.rs and crates/ui/src/ui.rs (toggle, seal).
import { cls, esc, icon, providerIcon, BRANDS } from "./base.js";
import { gradientSpinner, seal } from "./status.js";
import { repoTile } from "./sidebar.js";

/** glyph.rs `label` and `tone`. */
export const RUN = {
	waiting: ["Needs you", "waiting"],
	running: ["Working", "working"],
	succeeded: ["Done", "success-text"],
	failed: ["Failed", "failed"],
	skipped: ["Skipped", "text-4"],
	cancelled: ["Stopped", "text-4"],
};

/** strip_color in card.rs: the colour of each bar in the run strip. */
const BAR = { succeeded: "success", failed: "failed", waiting: "waiting", running: "accent", cancelled: "text-5", skipped: "text-6" };

/** glyph.rs `glyph`: waiting is an amber dot with a halo, running the gradient spinner, done the seal, failed a cross. */
export const runGlyph = (status, size = 13) =>
	status === "waiting"
		? `<span class="z-run-wait" style="--s:${size}px"><i></i></span>`
		: status === "running"
			? gradientSpinner(size)
			: status === "succeeded"
				? seal(size)
				: status === "failed"
					? icon("x-bold", size, "failed")
					: icon(status === "cancelled" ? "run-cancelled" : "run-skipped", size, "text-4");

/** ui::toggle: 30×18, SUCCESS when on. */
export const toggle = (on) => `<span role="switch" aria-checked="${on}" class="${cls("z-toggle", on && "z-on")}"><i></i></span>`;

/**
 * card.rs: tile, name and agent · repo, the switch, the facts (Trigger, Next, Folder, If missed), the last run with its strip, then Run now and Edit.
 * `last` is `{ status, when, note, strip: [status…] }`; with none the card says what it waits for.
 * @example automationCard({ name: "Nightly dependency check", provider: "claude", repo: "app-android", trigger: "Weekdays at 02:00", next: "Tomorrow 02:00", folder: "~/code/app-android", enabled: true, last: { status: "succeeded", when: "Today 02:00", note: "No outdated packages.", strip: ["succeeded"] } })
 */
export const automationCard = ({ name, provider = "claude", repo, trigger, next, folder, webhook, missed = "Skipped if over 12 hours late", enabled = true, last, never = "Never run" } = {}) => {
	const facts = [["Trigger", trigger], ["Next", enabled ? next : "Paused"], ...(webhook ? [["Webhook", `<code class="z-mono">${esc(webhook)}</code>`]] : []), ["Folder", folder], ...(missed ? [["If missed", missed]] : [])];
	const [label, tone] = last ? RUN[last.status] : [];
	const lastBox = last
		? `<div class="z-lastrun"><div class="z-lastrun-head">${runGlyph(last.status)}<span style="color:var(--z-${tone})">${label}</span><span>· ${esc(last.when)}</span><span class="z-grow"></span><span class="z-strip-bars">${(last.strip ?? []).map((s) => `<i style="background:var(--z-${BAR[s]})"></i>`).join("")}</span></div>${last.note ? `<p>${esc(last.note)}</p>` : ""}</div>`
		: `<div class="z-lastrun"><div class="z-lastrun-head">${icon("clock", 13, "text-3")}<span>${esc(never)}</span></div></div>`;
	return `<div class="${cls("z-ui z-auto", !enabled && "z-paused")}"><div class="z-auto-top">${repoTile(repo, 36)}<div class="z-grow"><b>${esc(name)}</b><span>${providerIcon(provider, 12, "text-2")}${esc(BRANDS[provider].name)} · ${esc(repo)}</span></div>${toggle(enabled)}</div><div class="z-facts">${facts
		.map(([k, v]) => `<div><span>${k}</span><span class="z-truncate">${k === "Webhook" ? v : esc(v)}</span></div>`)
		.join("")}</div>${lastBox}<div class="z-auto-foot"><span class="z-button z-button-primary z-small">${icon("play", 12)}Run now</span><span class="z-button z-button-secondary z-small">${icon("pencil", 12)}Edit</span><span class="z-grow"></span><span class="z-more">${icon("more", 14, "text-2")}</span></div></div>`;
};

/** overview.rs `need_card`: a run waiting on the user, "{name} · {ago}" and what it asks, with Open, Deny and Allow once. */
export const needCard = ({ name, ago = "just now", ask }) =>
	`<div class="z-ui z-need">${icon("warning", 16, "waiting-text")}<div class="z-grow"><div><b>${esc(name)}</b><span>· ${esc(ago)}</span></div><p>${esc(ask)}</p></div><span class="z-button z-button-secondary z-small">Open</span><span class="z-button z-small z-allow-once">Allow once</span></div>`;

/** overview.rs `tiles`: Active, Runs · 7 days, Failed · 7 days, Needs you. */
export const autoTiles = ({ active, total, week, failed = 0, waiting = 0 }) =>
	`<div class="z-ui z-tiles">${[["Active", `${active}<small>of ${total}</small>`], ["Runs · 7 days", week], ["Failed · 7 days", failed ? `<em style="color:var(--z-failed)">${failed}</em>` : failed], ["Needs you", waiting ? `<em style="color:var(--z-waiting-text)">${waiting}</em>` : waiting]]
		.map(([k, v]) => `<div><span>${k}</span><b>${v}</b></div>`)
		.join("")}</div>`;
