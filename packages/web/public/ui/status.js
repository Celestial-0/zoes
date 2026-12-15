// From crates/theme/src/theme.rs (spinner, gradient_spinner, gradient_still, dot_matrix) and crates/ui/src/ui.rs (tone, glyph, word, sweep, diffstat, meta_diff, status_label, seal, count_badge).
import { esc, icon, ink } from "./base.js";

const DIAGONALS = ["work-1", "work-2", "work-3", "work-4", "work-5"];
const cells = (f) => [0, 1, 2].flatMap((row) => [0, 1, 2].map((col) => f(row, col))).join("");

/** `gradient_spinner`: 3×3 dots tinted along the diagonal, a pulse sweeping from the top-left every 800ms. */
export const gradientSpinner = (size = 11) =>
	`<span class="z-gspin" style="--s:${size}px" aria-hidden="true">${cells((r, c) => `<i style="--c:var(--z-${DIAGONALS[r + c]});--d:${(r + c) / 8}"></i>`)}</span>`;

/** `gradient_still`: the spinner held, every dot lit (working, with motion reduced). */
export const gradientStill = (size = 11) =>
	`<span class="z-gspin z-still" style="--s:${size}px" aria-hidden="true">${cells((r, c) => `<i style="--c:var(--z-${DIAGONALS[r + c]})"></i>`)}</span>`;

const CROSS = [1, 0, 1, 0, 1, 0, 1, 0, 1];

/** `dot_matrix`: the spinner's grid at rest, `lit` dots in `color`, the rest at 10%. `lit` is "full" or "cross". */
export const dotMatrix = (size, color, lit = "full") =>
	`<span class="z-mtx" style="--s:${size}px;--c:${ink(color)}" aria-hidden="true">${CROSS.map((x) => `<i${lit === "full" || x ? ' class="on"' : ""}></i>`).join("")}</span>`;

/** `spinner`: the 8-spoke icon turned a whole spoke at a time, 800ms a turn. */
export const spinner = (size = 14, color = "text-4") => icon("spinner", size, color, "z-spin");

/** `ui::tone`: a session status's glyph and colours. Statuses that aren't an agent's (idle, draft…) have none. */
export const TONES = {
	needs: { glyph: "matrix", mark: "waiting", text: "waiting-text" },
	working: { glyph: "spinner", mark: "working", text: "accent" },
	moving: { glyph: "spinner", mark: "working", text: "accent" },
	done: { glyph: "matrix", mark: "success", text: "success-text" },
	failed: { glyph: "cross", mark: "failed", text: "failed-text" },
};

/** `ui::word`. */
export const WORDS = { needs: "Needs you", working: "Working", failed: "Failed", sent: "Sent", draft: "Draft", done: "Done", idle: "Idle", detached: "Not attached", moving: "Moving" };

/** `ui::glyph` for a status: gradient spinner, full matrix or cross, 11px; nothing for a status with no tone. */
export const statusGlyph = (state, size = 11) => {
	const t = TONES[state];
	if (!t) return "";
	if (t.glyph === "spinner") return gradientSpinner(size);
	return dotMatrix(size, t.mark, t.glyph === "cross" ? "cross" : "full");
};

/**
 * `ui::sweep`: `text` in `base` with a band of light 0.6 labels wide crossing it.
 * Defaults are the sidebar's (to SHIMMER over 2800ms); the chat's live label is `{ base: "text-4", peak: "text", period: 2200 }` (chat/shimmer.rs).
 */
export const sweep = (text, { base = "text-body", peak = "shimmer", period = 2800 } = {}) =>
	`<span class="z-sweep" style="--base:${ink(base)};--peak:${ink(peak)};--period:${period}ms;--frames:${Math.round(period / 50)}">${esc(text)}</span>`;

/** `ui::diffstat`: mono 11px, added in SUCCESS_TEXT, removed in FAILED. */
export const diffstat = (added, removed) => metaDiff(added, removed, 11);

/** `ui::meta_diff`: "+n −n", gap 0.6 of the size. */
export const metaDiff = (added, removed, size = 11) =>
	`<span class="z-diffstat" style="--s:${size}px"><b class="z-add">+${added}</b><b class="z-del">−${removed}</b></span>`;

/** `ui::status_label`: a card's status as coloured text, its glyph then its word; Done can add its diff stats. */
export const statusLabel = (state, { added, removed } = {}) => {
	const t = TONES[state];
	if (!t) return state === "detached" ? `<span class="z-status-label" style="color:var(--z-text-2)">${WORDS[state]}</span>` : "";
	const stats = state === "done" && added != null ? metaDiff(added, removed, 11) : "";
	return `<span class="z-status-label" style="color:${ink(t.text)}">${statusGlyph(state)}${WORDS[state]}${stats}</span>`;
};

/** `ui::seal`: the green badge with a white check. */
export const seal = (size = 16) => `<span class="z-seal" style="--s:${size}px">${icon("badge", size, "success")}${icon("check-seal", size, "#fff")}</span>`;

/** `ui::count_badge`: amber, 16 high, bold white 10px; "Nk+" past 999. */
export const countBadge = (n) => `<span class="z-count">${n >= 1000 ? `${Math.floor(n / 1000)}k+` : n}</span>`;
