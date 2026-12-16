// Demo: advance a ticket by clicking Start or dragging it to Working.
import { BRANDS, COLUMNS, LABELS, dot, esc, icon, metaDiff, providerIcon } from "../ui/kit.js";
import { BOARD } from "../ui/fixture.js";
import { canvas, p, stage, wait } from "./lib.js";

export const frames = [{ w: 1320, h: 580 }];
const LIMIT = 3;
const cards = (col) => BOARD.find((c) => c.col === col).cards;
const [restore, webhook] = cards("working");

export const init = () => ({
	todo: [...cards("todo"), { key: "APP-22", title: webhook.title, priority: webhook.priority, labels: webhook.labels, project: webhook.project, ago: "3h" }],
	queued: [],
	working: [
		{ ...restore, labels: ["Infra"], ago: "4h" },
		{ key: "APP-20", title: "Add haptic feedback when approving a request", priority: 3, labels: ["Feature"], project: "app-ios", agent: "codex", added: 21, removed: 2, ago: "5h" },
		{ key: "APP-15", title: "Upgrade to React Native 0.81", priority: 2, labels: ["Infra"], project: "app-android", agent: "claude", added: 57, removed: 32, ago: "1d" },
	],
	review: [
		{ ...cards("review")[0], ago: "1d" },
		{ key: "APP-13", title: "Fix the keyboard inset on smaller iPhone screens", priority: 3, labels: ["Bug"], project: "app-ios", agent: "claude", pr: 212, ago: "2d" },
		{ key: "APP-12", title: "Document the webhook payload", priority: 4, labels: ["Docs"], project: "app-hook", agent: "codex", pr: 211, ago: "2d" },
	],
	done: [
		{ ...cards("needs")[0], ago: "1d", added: 12, removed: 9 },
		{ key: "APP-11", title: "Restore the last active session when the app opens", priority: 3, labels: ["Feature"], project: "app-android", agent: "claude", added: 36, removed: 5, ago: "3d" },
	],
	query: "",
	label: "",
});

const priorities = { 1: ["urgent", "failed-text"], 2: ["high", "failed"], 3: ["medium", "waiting"], 4: ["low", "goal-text"] };
const projects = { "app-android": "goal-text", "app-ios": "success-text", "app-hook": "work-4" };

const ticket = (card, col) => {
	const { key, title, priority, labels, project, ago, agent, pr, added, removed } = card;
	const [level, color] = priorities[priority];
	const [name, glyph] = COLUMNS[col];
	return `<div class="z-ticket" data-key="${key}"${col === "todo" ? ' draggable="true"' : ""}>
		<span class="l-priority" title="${level} priority">${icon("priority-" + level, 14, color)}</span>
		<div class="z-ticket-title">${esc(title)}</div>
		<div>${key} · Created ${ago} ago</div>
		<div class="l-labels">${dot(8, projects[project])}${project}${labels.map((l) => `${dot(8, LABELS[l])}${l}`).join("")}</div>
		<div class="l-ticket-foot">${icon(glyph, 13)}${name}<span class="z-grow"></span>
			${pr ? `${icon("pull-request", 13)}#${pr}` : added != null ? metaDiff(added, removed, 12) : ""}
			${agent ? `<span class="l-assignee" title="${BRANDS[agent].name}">${providerIcon(agent, 15, BRANDS[agent].color)}</span>` : `<button type="button" class="z-quick" aria-label="Start ${key}">${icon("play", 12)}Start</button>`}
		</div>
	</div>`;
};

export const view = (s) => {
	const columns = ["todo", "queued", "working", "review", "done"].filter((col) => col !== "queued" || s.queued.length);
	let count = 0;
	const board = columns.map((col) => {
		const [name, glyph, color] = COLUMNS[col];
		const visible = s[col].filter((c) => (!s.label || c.labels.includes(s.label)) && `${c.key} ${c.title} ${c.project}`.toLowerCase().includes(s.query));
		count += visible.length;
		return `<div class="z-col" data-col="${col}">
			<div class="z-col-head">${icon(glyph, 14, color)}${name}<span class="z-col-count">${visible.length}</span></div>
			<div class="z-col-cards">${visible.map((c) => ticket(c, col)).join("")}</div>
		</div>`;
	}).join("");
	return {
		board,
		count: `${count} ticket${count === 1 ? "" : "s"}`,
		meter: `<span class="z-meter">${Array.from({ length: LIMIT }, (_, i) => `<i class="${i < s.working.length ? "z-on" : ""}"></i>`).join("")}<span>${s.working.length} of ${LIMIT} working</span></span>`,
	};
};

export const html = (v) => [canvas(frames[0].w, frames[0].h, `<div class="z-board">
	<div class="z-board-bar">
		<div class="l-board-path"><span>Zoes &nbsp;/</span> Workspace <span>/</span> <b>Board</b></div>
		${p("meter", v.meter)}
		<span data-part="count">${v.count}</span>
		<label class="z-board-search">${icon("search", 15)}<input type="search" placeholder="Search" aria-label="Search tickets"></label>
		<label class="l-filter">${icon("filter", 15)}<select aria-label="Filter by label"><option value="">Filter</option>${Object.keys(LABELS).map((l) => `<option>${l}</option>`).join("")}</select></label>
		<button type="button" class="l-compact" title="Compact" aria-pressed="false">${icon("shrink", 15)}Compact</button>
	</div>
	<div class="z-cols">${p("board", v.board)}</div>
</div>`, "l-card")];

export const mount = (root) => {
	const s = init();
	root.tabIndex = -1;
	const finish = async (card) => {
		await wait(root, 3600);
		s.working.splice(s.working.indexOf(card), 1);
		s.done.unshift({ ...card, added: card.added ?? 18, removed: card.removed ?? 4 });
		ui.say(`${card.key} is done`);
		promote();
		ui.draw();
	};
	const promote = () => {
		if (!s.queued.length || s.working.length >= LIMIT) return;
		const next = s.queued.shift();
		s.working.push(next);
		ui.say(`${next.key} started in its own worktree`);
		finish(next);
	};
	const start = (key) => {
		const index = s.todo.findIndex((c) => c.key === key);
		const [card] = s.todo.splice(index, 1);
		s.queued.push({ ...card, agent: "claude" });
		ui.say(`${card.key} queued`);
		promote();
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".z-quick": [(_, el) => start(el.closest(".z-ticket").dataset.key), (_, el) => el.getAttribute("aria-label")],
			".l-compact": (_, el) => el.setAttribute("aria-pressed", el.getAttribute("aria-pressed") !== "true"),
		},
	});
	root.querySelector("input").addEventListener("input", (e) => {
		s.query = e.target.value.trim().toLowerCase();
		ui.draw();
	});
	root.querySelector("select").addEventListener("change", (e) => {
		s.label = e.target.value;
		ui.draw();
	});

	let drag;
	root.addEventListener("dragstart", (e) => {
		drag = e.target.closest("[draggable]")?.dataset.key;
		if (drag) e.dataTransfer.effectAllowed = "move";
	});
	root.addEventListener("dragend", () => { drag = null; });
	root.addEventListener("dragover", (e) => {
		if (drag && e.target.closest("[data-col=working]")) e.preventDefault();
	});
	root.addEventListener("drop", (e) => {
		if (!drag || !e.target.closest("[data-col=working]")) return;
		e.preventDefault();
		start(drag);
		drag = null;
		ui.draw();
	});
	finish(s.working[0]);
};
