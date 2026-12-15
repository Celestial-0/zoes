// From crates/pocket/src/palette.rs (placeholder, groups, actions, footer) and crates/ui/src/ui.rs (palette_row, kbd).
import { cls, esc, icon, kbd } from "./base.js";
import { fileIcon } from "./changes.js";

const lead = (l = {}) =>
	l.waiting ? '<span class="z-dot" style="--s:8px;background:var(--z-waiting)"></span>' : l.file ? fileIcon(l.file, 16) : l.html ?? icon(l.icon ?? "sparkle", 13, "text-2");

/** `ui::palette_row`: h 40, radius 10; a 24px lead tile, the title (medium), the detail (12.5 TEXT_2), keys; the selected row in ACCENT_BG with ↵. */
const paletteRow = ({ lead: l, title, detail = "", keys, selected }) =>
	`<div class="${cls("z-prow", selected && "z-on")}"><span class="z-plead">${lead(l)}</span><span class="z-ptitle z-truncate">${esc(title)}</span><span class="z-pdetail z-truncate">${esc(detail)}</span>${selected ? kbd("↵") : keys ? kbd(keys) : ""}</div>`;

/**
 * The command palette (⌘K): "Search sessions, files and actions…", grouped results (Up next, Sessions, Locals, Worktrees, Files, Actions) and the key hints.
 * A session's detail reads "project · branch · agent · status".
 * @example palette({ groups: [{ label: "Up next", rows: [{ lead: { waiting: true }, title: "Fix stale terminal reveal", detail: "app-android · fix/restore-handoff · Codex · Needs you", selected: true }] }] })
 */
export const palette = ({ query = "", groups = [], width = 660, board = false } = {}) =>
	`<div class="z-ui z-pop z-sheet z-palette" style="--pw:${width}px"><div class="z-pinput">${icon("search", 17, "text-3")}<span class="z-grow">${
		query ? `${esc(query)}<i class="z-caret"></i>` : `<span class="z-placeholder">${board ? "Type a command or search tickets…" : "Search sessions, files and actions…"}</span>`
	}</span><span class="z-pesc">esc</span></div><div class="z-presults">${groups
		.map((g) => `<div class="z-pgroup">${esc(g.label)}</div>${g.rows.map(paletteRow).join("")}`)
		.join("")}</div><div class="z-pfoot"><span><b>↑↓</b> Navigate</span><span><b>↵</b> Open</span><span class="z-grow"></span><span>Tab to filter by project</span><span><b>esc</b> Close</span></div></div>`;
