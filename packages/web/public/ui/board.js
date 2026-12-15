// From crates/pocket/src/board/{logic,parts,column,card,page,top_bar,composer,tabs}.rs and crates/ui/src/ui.rs (quick_button, card_pill).
import { cls, esc, icon, providerIcon } from "./base.js";
import { metaDiff } from "./status.js";

/** board/logic.rs COLS and board/parts.rs status glyphs, 14px. */
export const COLUMNS = {
	todo: ["To do", "status-todo", "text-4"],
	queued: ["Queued", "status-queued", "text-3"],
	working: ["Working", "status-half", "working"],
	needs: ["Needs you", "status-needs", "text"],
	done: ["Done", "status-three-quarters", "success"],
	review: ["In review", "status-full", "goal-text"],
	merged: ["Merged", "status-merged", "indigo"],
	closed: ["Closed", "status-closed", "text-4"],
};

/** board/parts.rs priority glyphs: 1 urgent in WORKING, 2–4 in TEXT_3, none in TEXT_4. */
const PRIORITY = { 1: ["priority-urgent", "working"], 2: ["priority-high", "text-3"], 3: ["priority-medium", "text-3"], 4: ["priority-low", "text-3"], 0: ["priority-none", "text-4"] };

/** board/logic.rs default labels. */
export const LABELS = { Bug: "#eb5757", Feature: "#bb87fc", Docs: "#4ea7fc", Infra: "#f2994a" };

/**
 * board/card.rs: the key (mono 11.5, "ZOE-12"), the agent's mark, a two-line title, then priority, labels, project and diff or age.
 * `note` is "Asked", "Failed" or "Stopped"; `action` is a quick button ("Start…", "Create PR") or an ink button ("Answer", "Start again").
 */
export const ticketCard = ({ key, title, agent, priority = 0, labels = [], project, added, removed, ago, note, action, pr, col }) => {
	const [pg, pc] = PRIORITY[priority];
	const ink = action === "Answer" || action === "Start again";
	const glyph = { "Start…": "play", "Create PR": "pull-request", Answer: "reply", "Start again": "reload" }[action];
	return `<div class="${cls("z-ticket", col === "needs" && "z-needs")}"><div class="z-ticket-top"><span class="z-key">${esc(key)}</span><span class="z-grow"></span>${agent ? providerIcon(agent, 12, "text-2") : ""}</div><div class="z-ticket-title">${esc(title)}</div>${
		note ? `<div class="z-ticket-note">${esc(note)}</div>` : ""
	}<div class="z-ticket-meta"><span class="z-prio">${icon(pg, 14, pc)}</span>${labels.map((l) => `<span class="z-label"><i style="background:${LABELS[l]}"></i>${esc(l)}</span>`).join("")}${
		project ? `<span class="z-ticket-project">${icon("folder", 12, "text-3")}${esc(project)}</span>` : ""
	}${pr ? `<span class="z-card-pill">${icon("pull-request", 12)}#${pr}</span>` : ""}<span class="z-grow"></span>${added != null ? metaDiff(added, removed, 11.5) : ago ? `<span class="z-ago">${esc(ago)}</span>` : ""}</div>${
		action ? `<div class="z-ticket-actions"><span class="${ink ? "z-ink-button" : "z-quick"}">${icon(glyph, ink ? 11 : 12)}${esc(action)}</span></div>` : ""
	}</div>`;
};

/** board/column.rs: 292 wide, radius 14, FILL_1; the head is the column's glyph, name and count (Needs you's in an ink pill). */
export const boardColumn = ({ col, cards = [] }) => {
	const [name, glyph, color] = COLUMNS[col];
	const count = col === "needs" ? `<span class="z-needs-count">${cards.length}</span>` : `<span class="z-col-count">${cards.length}</span>`;
	return `<div class="z-col" data-col="${col}"><div class="z-col-head">${icon(glyph, 14, color)}<span>${name}</span>${count}<span class="z-grow"></span>${col === "todo" ? `<span class="z-head-button">${icon("plus", 14, "text-2")}</span>` : ""}<span class="z-head-button">${icon("more", 14, "text-2")}</span></div><div class="z-col-cards">${cards.map((c) => ticketCard({ ...c, col })).join("")}</div></div>`;
};

/**
 * The Board page: its bar (title, search, slot meter, New) and the columns.
 * @example board({ working: 2, limit: 3, columns: [{ col: "todo", cards: [{ key: "ZOE-14", title: "Retry webhook deliveries", priority: 2, labels: ["Bug"], project: "app-hook", action: "Start…" }] }] })
 */
export const board = ({ columns = [], working = 0, limit = 3, bar = true } = {}) =>
	`<div class="z-ui z-board">${
		bar
			? `<div class="z-board-bar"><b>Board</b><span class="z-board-search">${icon("search", 14, "text-3")}<span class="z-grow">Search tickets</span><kbd>/</kbd></span><span class="z-grow"></span><span class="z-meter">${Array.from({ length: limit }, (_, i) => `<i class="${i < working ? "z-on" : ""}"></i>`).join("")}<span>${working} of ${limit} working</span></span><span class="z-button z-button-primary">${icon("plus", 12)}New<span class="z-new-key">N</span></span></div>`
			: ""
	}<div class="z-cols">${columns.map(boardColumn).join("")}</div></div>`;
