// From crates/pocket/src/desktop/chrome.rs (RAIL, HEADER, LIGHTS_AT, CARD_RADIUS), sidebar/rail.rs, desktop/pages.rs, panels.rs (shell), panels/strip.rs, panels/tab_face.rs and crates/ui/src/ui.rs (breadcrumb, page_bar).
import { cls, esc, icon, providerIcon, providerName } from "./base.js";
import { statusGlyph } from "./status.js";

/** desktop/pages.rs `page_list!`, in order. */
export const PAGES = [
	["activity", "Activity", "radar"],
	["board", "Board", "blocks"],
	["automations", "Automations", "bolt"],
];

/** sidebar/rail.rs: 48 wide, 36px buttons (radius 9, 18px icons) from HEADER+8 down, Settings at the foot. */
export const rail = ({ active } = {}) =>
	`<nav class="z-rail" aria-label="Pages">${PAGES.map(
		([id, name, glyph]) => `<span class="${cls("z-rail-btn", active === id && "z-on")}" title="${name}">${icon(glyph, 18)}</span>`,
	).join("")}<span class="z-rail-btn z-rail-foot" title="Settings">${icon("settings", 18)}</span></nav>`;

/**
 * The window: traffic lights, the rail, the sidebar and the main card (`shell` in panels.rs: 8pt in, 1px SEPARATOR, radius 12).
 * Drawn at the app's own size in points; scale it with `fit()` from fit.js or a `--zs` style.
 * @example appWindow({ sidebar: sidebar({...}), main: tabStrip({...}) + transcript([...]) })
 */
export const appWindow = ({ width = 1440, height = 900, rail: page = null, sidebar = "", main = "", lights = true, interactive = false, label = "Zoes", className = "" } = {}) =>
	`<div class="${cls("z-ui z-window", className)}" style="--w:${width}px;--h:${height}px" role="${interactive ? "group" : "img"}" aria-label="${esc(label)}">${
		lights ? '<span class="z-lights" aria-hidden="true"><i></i><i></i><i></i></span>' : ""
	}${page === false ? "" : rail({ active: page })}${sidebar}<div class="z-shell"><div class="z-card">${main}</div></div></div>`;

/** panels/tab_face.rs: an agent tab is the session glyph, its title, then its status mark; panel tabs are their own icon and name. */
export const PANEL_TABS = {
	sessions: ["sessions", "Sessions"],
	files: ["copy", "Files"],
	changes: ["branch", "Changes"],
	pr: ["github", "Pull request"],
	browser: ["globe", "Browser"],
	terminal: ["terminal", "Terminal"],
	simulator: ["phone", "Simulator"],
	sidechat: ["sidechat", "Sidechat"],
};

const tab = ({ panel, title, state, selected, glyph }, interactive) => {
	const [g, name] = panel ? PANEL_TABS[panel] : [glyph ?? "session", title];
	const classes = cls("z-tab", selected && "z-on");
	const content = `${icon(g, 14)}<span class="z-truncate">${esc(title ?? name)}</span>${statusGlyph(state)}`;
	return interactive ? `<button type="button" class="${classes}">${content}</button>` : `<span class="${classes}">${content}</span>`;
};

/**
 * panels.rs strip: 40 high, tabs 28 high (radius 7, 13px medium), then +, a filler, expand, Tools and the side-panel toggle.
 * @example tabStrip({ tabs: [{ title: "Fix stale terminal reveal", state: "working", selected: true }, { panel: "changes" }] })
 */
export const tabStrip = ({ tabs = [], tools = true, interactive = false } = {}) =>
	`<div class="z-strip">${tabs.map(t => tab(t, interactive)).join("")}<span class="z-strip-btn">${icon("plus", 14)}</span><span class="z-grow"></span>${
		tools ? `<span class="z-strip-btn">${icon("expand", 13)}</span><span class="z-strip-btn">${icon("layout-grid", 13)}</span><span class="z-strip-btn">${icon("sidebar-right", 14)}</span>` : ""
	}</div>`;

/** `ui::breadcrumb`: slashes in TEXT_6; the last crumb TEXT semibold, the rest TEXT_2. A host leads unless it's This Mac (spaces.rs). */
export const breadcrumb = (crumbs) =>
	`<span class="z-crumbs">${crumbs.map((c, i) => `${i ? '<i>/</i>' : ""}<span class="${cls(i === crumbs.length - 1 && "z-last")}">${esc(c)}</span>`).join("")}</span>`;

/** `ui::page_bar` (42 high) with a breadcrumb and optional meta items, separated by 3px TEXT_6 dots. */
export const pageBar = ({ crumbs = [], meta = [], trail = "" } = {}) =>
	`<div class="z-pagebar">${breadcrumb(crumbs)}${meta.length ? `<span class="z-meta">${meta.map((m) => `<span>${m}</span>`).join("")}</span>` : ""}<span class="z-grow"></span>${trail}</div>`;

/** `ui::provider_label`: the provider's 12px mark and name. */
export const providerLabel = (id) => `<span class="z-provider">${providerIcon(id, 12)}${esc(providerName(id))}</span>`;
