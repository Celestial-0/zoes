// From crates/theme/src/theme.rs (icon, BRANDS, provider_icon) and crates/ui/src/ui.rs (mark_letter, kbd, os_keys, dot, button).
import { ICONS } from "./icons.js";

export const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** A token name (`text-3` for the desktop's, `zi-text` for the iPhone app's), a CSS colour, or `currentColor`, as a CSS colour. */
export const ink = (c) =>
	!c || c === "currentColor" || /^(#|var\(|rgb|hsl|transparent)/.test(c) ? c || "currentColor" : c.startsWith("zi-") ? `var(--${c})` : `var(--z-${c})`;

/**
 * The app's `icon(name, size, color)`.
 * @throws when `name` isn't a file in crates/theme/assets/icons, so a typo fails the build instead of drawing nothing.
 * @example icon("search", 15, "text-3")
 */
export const icon = (name, size = 16, color = "currentColor", cls = "") => {
	if (!ICONS[name]) throw new Error(`No icon "${name}" in crates/theme/assets/icons`);
	return `<span class="z-icon${cls ? ` ${cls}` : ""}" style="--s:${size}px;color:${ink(color)}" aria-hidden="true">${ICONS[name]}</span>`;
};

/** theme.rs BRANDS, in `agents::providers::ALL` order. */
export const BRANDS = {
	claude: { name: "Claude Code", short: "Claude", color: "agent-claude", glyph: "claude", tinted: true },
	codex: { name: "Codex", short: "Codex", color: "agent-codex", glyph: "openai", tinted: false },
	cursor: { name: "Cursor CLI (Grok Build)", short: "Cursor", color: "text-2", glyph: "cursor", tinted: false },
	grok: { name: "Grok Build", short: "Grok", color: "text-2", glyph: "grok", tinted: false },
	opencode: { name: "OpenCode", short: "OpenCode", color: "text-2", glyph: "opencode", tinted: false },
	pi: { name: "Pi", short: "Pi", color: "text-2", glyph: "pi", tinted: false },
	omp: { name: "omp", short: "omp", color: "agent-omp", glyph: "omp", tinted: true },
	fx: { name: "fx", short: "fx", color: "text-2", glyph: "fx", tinted: false },
	hermes: { name: "Hermes Agent", short: "Hermes", color: "text-2", glyph: "hermes", tinted: false },
	antigravity: { name: "Antigravity", short: "Antigravity", color: "agent-antigravity", glyph: "antigravity", tinted: true },
};

/** `provider_icon`: a tinted brand's mark in its own colour, any other in `color`; a provider with no brand is a terminal. */
export const providerIcon = (id, size = 14, color = "text-2") => {
	const b = BRANDS[id];
	return icon(b?.glyph ?? "terminal", size, b?.tinted ? b.color : color);
};

export const providerName = (id) => BRANDS[id]?.name ?? "Shell";

/** `mark_letter`: one letter from the name's last dash-separated word ("app-ios" is I). */
export const markLetter = (name) => {
	const word = name.split("-").filter(Boolean).pop() ?? name;
	return (word[0] ?? "").toUpperCase();
};

/** `ui::kbd`: one chip per space-separated key. */
export const kbd = (keys) => `<span class="z-kbd">${keys.split(/\s+/).map((k) => `<kbd>${esc(k)}</kbd>`).join("")}</span>`;

/** `ui::dot`. */
export const dot = (size, color) => `<span class="z-dot" style="--s:${size}px;background:${ink(color)}"></span>`;

/** `ui::button`: 32 high, radius 16, 13px. `variant` is primary, glass, secondary, ghost, accent or danger. */
export const button = (label, { variant = "secondary", icon: lead, large = false, keys } = {}) =>
	`<span class="z-button z-button-${variant}${large ? " z-button-large" : ""}">${lead ? icon(lead, 14) : ""}${esc(label)}${keys ? `<span class="z-button-kbd">${esc(keys)}</span>` : ""}</span>`;

/** Class names for `cls(a && "x", "y")`. */
export const cls = (...names) => names.filter(Boolean).join(" ");
