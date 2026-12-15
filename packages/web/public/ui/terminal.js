// From crates/pocket/src/terminal_view/pane.rs (padding, tab label), terminal_view/cursor.rs, panels/tab_face.rs, panels.rs (pane_fill) and crates/store/src/prefs/terminal.rs (Geist Mono 12, 150% line height, padding 14).
import { cls, esc, icon } from "./base.js";

const seg = (s) => (typeof s === "string" ? esc(s) : `<span style="color:var(--z-${s[1]})">${esc(s[0])}</span>`);

// The CLI is read-only inside Zoes. Static examples that create sessions always run outside it.
const createsSession = (lines) => lines.flat().some((s) => typeof s === "string" && s.includes("zoes session create"));

/**
 * A terminal pane under its tab strip. A shell tab is named for its command ("zsh"); an agent terminal for its provider.
 * `lines` are strings or arrays of segments, each a string or `[text, token]` (e.g. `["✓", "success-text"]`).
 * The terminal's ANSI palette isn't ported: colour segments with theme tokens.
 * @example terminal({ tabs: [{ label: "zsh", selected: true }], lines: [[["$ ", "text-3"], "pnpm test"], [["✓", "success-text"], " 48 passed"]] })
 */
export const terminal = ({ tabs = [{ label: "zsh", selected: true }], lines = [], cursor = true, strip = true, external = createsSession(lines) } = {}) =>
	`<div class="z-ui z-term">${
		external ? '<b class="z-external-shell">External shell · zsh</b>' : strip
			? `<div class="z-strip">${tabs.map((t) => `<span class="${cls("z-tab", t.selected && "z-on")}">${icon("terminal", 14)}<span class="z-truncate">${esc(t.label)}</span>${t.busy ? '<span class="z-dot" style="--s:6px;background:var(--z-accent)"></span>' : ""}</span>`).join("")}<span class="z-strip-btn">${icon("plus", 14)}</span></div>`
			: ""
	}<div class="z-term-body">${lines.map((l, i) => `<div class="z-term-line">${(Array.isArray(l) ? l : [l]).map(seg).join("")}${cursor && i === lines.length - 1 ? '<i class="z-cursor"></i>' : ""}</div>`).join("")}</div></div>`;
