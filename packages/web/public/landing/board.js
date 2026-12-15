// Demo: advance a ticket by clicking Start… or dragging it to Working. Draws board/{logic,parts,column,card,page}.rs through the kit.
import { board } from "../ui/kit.js";
import { BOARD } from "../ui/fixture.js";
import { canvas, p, stage, wait } from "./lib.js";

export const frames = [{ w: 940, h: 510 }];
const LIMIT = 3;

const cards = (col) => BOARD.find((c) => c.col === col).cards;
const [restore, webhook] = cards("working");

export const init = () => ({
	todo: [...cards("todo"), { key: "APP-22", title: webhook.title, priority: webhook.priority, labels: webhook.labels, project: webhook.project, ago: "3h" }].map((c) => ({ ...c, action: "Start…" })),
	queued: [],
	working: [restore],
	done: [],
	review: cards("review"),
});

export const view = (s) => ({
	board: board({
		columns: ["todo", "queued", "working", "done", "review"].filter((col) => s[col].length || (col === "working" && s.todo.length)).map((col) => ({ col, cards: s[col] })),
		working: s.working.length,
		limit: LIMIT,
	}),
});

export const html = (v) => [canvas(940, 510, p("board", v.board), "l-card")];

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
	const start = (i) => {
		const [card] = s.todo.splice(i, 1);
		s.queued.push({ ...card, agent: "claude", action: undefined, ago: undefined });
		ui.say(`${card.key} queued`);
		promote();
	};
	const ui = stage(root, { state: s, view, on: { ".z-quick": [start, (i) => `Start ${s.todo[i].key}`] } });

	let drag = -1;
	const mark = () => root.querySelectorAll("[data-col=todo] .z-ticket").forEach((t) => t.setAttribute("draggable", "true"));
	new MutationObserver(mark).observe(root, { childList: true, subtree: true });
	mark();
	root.addEventListener("dragstart", (e) => {
		const t = e.target.closest?.("[data-col=todo] .z-ticket");
		drag = t ? [...root.querySelectorAll("[data-col=todo] .z-ticket")].indexOf(t) : -1;
		if (drag >= 0) e.dataTransfer.effectAllowed = "move";
	});
	root.addEventListener("dragover", (e) => {
		if (drag >= 0 && e.target.closest("[data-col=working]")) e.preventDefault();
	});
	root.addEventListener("drop", (e) => {
		if (drag < 0 || !e.target.closest("[data-col=working]")) return;
		e.preventDefault();
		start(drag);
		drag = -1;
		ui.draw();
	});
	finish(s.working[0]);
};
