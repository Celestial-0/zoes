// From crates/pocket/src/delegated/panel.rs (section, row, phase_look, draw_session, draw_full) and delegated/child_view.rs (by_label).
import { cls, esc, icon, providerIcon } from "./base.js";
import { dotMatrix, gradientSpinner } from "./status.js";

/** panel.rs `phase_look`: the label and its colour. */
const LOOK = { starting: ["Starting", "text-3"], working: ["Working", "text-3"], asking: ["Needs you", "waiting-text"], done: ["Done", "text-3"], failed: ["Failed", "failed-text"] };

/** panel.rs `glyph`: working runs the gradient spinner, done and failed the small matrices. */
const mark = (phase) => (phase === "working" || phase === "starting" ? gradientSpinner(12) : phase === "done" ? dotMatrix(12, "success") : phase === "failed" ? dotMatrix(12, "failed", "cross") : dotMatrix(12, "waiting"));

const heading = (name, n, color = "text-3") => `<div class="z-dsec" style="color:var(--z-${color})">${name}<span>${n}</span></div>`;

/**
 * One delegated session: its agent's mark, the title, then "Working · 0:48" (status in its colour, elapsed in the code font), and its glyph.
 * `selected` marks the row whose chat is open.
 */
export const delegatedRow = ({ title, provider = "claude", phase = "working", elapsed = "0:00", selected = false }) =>
	`<div class="${cls("z-drow", selected && "z-on")}"><span class="z-dmark">${providerIcon(provider, 14, "text")}</span><div class="z-grow"><div class="z-dtitle z-truncate">${esc(title)}</div><div class="z-dsub"><span style="color:var(--z-${LOOK[phase][1]})">${LOOK[phase][0]}</span>·<span class="z-mono">${esc(elapsed)}</span></div></div><span class="z-dend">${mark(phase)}</span></div>`;

/** draw_full: "Session / Delegated N", the Working group, then Ended. */
export const delegatedPanel = ({ rows = [] } = {}) => {
	const running = rows.filter((r) => !["done", "failed"].includes(r.phase));
	const ended = rows.filter((r) => ["done", "failed"].includes(r.phase));
	return `<div class="z-ui z-delegated"><div class="z-dhead"><span class="z-dback">${icon("back", 12, "text-3")}Session</span><i>/</i><b>Delegated</b>${rows.length ? `<span class="z-dcount">${rows.length}</span>` : ""}</div>${
		rows.length
			? `${running.length ? heading("Working", running.length) + running.map(delegatedRow).join("") : ""}${ended.length ? heading("Ended", ended.length) + ended.map(delegatedRow).join("") : ""}`
			: '<p class="z-dempty">No sessions delegated from this chat.</p>'
	}</div>`;
};

/** child_view.rs `by_label`: "Delegated by Claude · 15:34". */
export const delegatedBy = (who, time) => `<div class="z-ui z-dby">${icon("session", 13, "text-3")}Delegated by ${esc(who)}${time ? ` · ${esc(time)}` : ""}</div>`;
