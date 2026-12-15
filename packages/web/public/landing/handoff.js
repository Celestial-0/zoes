// Demo: move a running session from This Mac to devbox through the composer's machine chip and the Move to another machine modal. Draws sidebar/machine_menu.rs, chat/composer/host_chip.rs and handoff/view.rs through the kit.
import { button, icon, composer, composerFooter, sidebar, tabStrip, transcript } from "../ui/kit.js";
import * as fixture from "../ui/fixture.js";
import { handoffModal, hostChip, hostMenu, moveStatus } from "../ui/handoff.js";
import { desk, dock, fill, p, stage, reduced } from "./lib.js";

export const frames = [{ w: 900, h: 554 }];
const MACHINES = fixture.MACHINES.slice(0, 2);
const DEVBOX = { ...MACHINES[1], sub: "Connected · has app-android" };
const SESSION = fixture.PROJECTS[0].rows[0];

export const init = () => ({ where: "This Mac", menu: null, modal: false, pending: false, moving: false });

const rows = (s) => [{ ...SESSION, state: s.moving ? "moving" : "working" }];

export const view = (s) => {
	const at = MACHINES.find((m) => m.name === s.where);
	const moved = s.where !== "This Mac";
	const pending = s.pending ? `<div class="l-pending">${icon("clock", 14, "text-3")}Moves to devbox when Claude finishes${button("Cancel", { variant: "ghost" })}${button("Move now", { variant: "ghost" })}</div>` : "";
	const chip = moved || s.moving || s.pending ? "" : hostChip(at, !!s.menu);
	const items = fixture.CHAT.slice(0, moved ? 2 : 3);
	if (moved) items.push({ kind: "text", md: "Moved to **devbox**. The branch and the uncommitted files came with the conversation, and I picked up where I left off." });
	items.push({ kind: "working", model: "Opus 5.5", secs: moved ? 71 : 48 });
	return {
		side: sidebar({
			width: 232,
			machine: at,
			projects: moved
				? [{ name: "app-android", rows: rows(s) }]
				: [{ name: "app-android", rows: [...rows(s), ...fixture.PROJECTS[0].rows.slice(1, 3)] }, { name: "app-hook", rows: fixture.PROJECTS[2].rows }],
		}),
		main:
			tabStrip({ tabs: [{ title: SESSION.title, state: s.moving ? "moving" : "working", selected: true }, { panel: "changes" }] }) +
			fill(transcript(items, { width: 520 }), true) +
			dock(`${pending}${composer({ state: "working", width: 520 })}<div class="l-footrow">${chip}${composerFooter({ branch: SESSION.branch, hint: s.moving ? "" : "Working · esc to stop" })}</div>`),
		menu: s.menu ? hostMenu({ machines: MACHINES, add: false, current: s.where, asking: s.menu === "ask" ? { machine: "devbox", agent: "Claude" } : undefined }) : "",
		modal: s.modal ? `<div class="l-scrim">${handoffModal({ agent: "Claude", project: "app-android", worktree: "refactor-restore-hook", machines: [DEVBOX], chosen: "devbox" })}</div>` : "",
		note: moved ? "The session and its changes are now on devbox." : s.moving ? "Moving the session to devbox…" : s.pending ? "The move will start when Claude finishes." : "Choose This Mac below the composer to move the session to devbox.",
		status: s.moving || moved ? moveStatus("devbox", moved) : "",
	};
};

export const html = (v) => [
	desk({ w: 900, h: 554, label: "A running session and the machine chip on its composer. The chip's menu moves the session to another machine.", side: p("side", v.side), main: p("main", v.main, "l-main l-rel") + p("menu", v.menu, "l-over l-menu") + p("modal", v.modal, "l-over l-modal-wrap") + p("status", v.status, "l-over l-status") }),
];
export const controls = (v) => `<p class="l-note" data-part="note">${v.note}</p><div class="l-tools"><button type="button" class="s-btn s-btn-ghost s-btn-small l-reset">Start over</button></div>`;

export const mount = (root) => {
	const s = init();
	let timer;
	const cancel = () => {
		clearTimeout(timer);
		s.pending = false;
		s.modal = false;
	};
	const move = () => {
		cancel();
		s.moving = true;
		ui.draw();
		ui.say("Moving the session to devbox");
		timer = setTimeout(() => {
			s.moving = false;
			s.where = "devbox";
			ui.draw();
			ui.say("The session is now on devbox");
		}, reduced() ? 0 : 2400);
	};
	const menu = (step) => {
		s.menu = step;
		ui.draw();
		root.querySelector(step ? ".z-pick:not(.z-here)" : ".z-hostchip").focus();
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".z-x": [cancel, "Close"],
			".l-modal-wrap .z-button, .l-pending .z-button": (i) => i === 0 ? cancel() : move(),
			".l-menu .z-other": () => menu("machines"),
			".l-menu .z-pick:not(.z-here)": (i) => {
				if (s.menu === "machines") return menu("ask");
				s.menu = null;
				if (i === 0) s.modal = true;
				else {
					s.pending = true;
					ui.say("Moves to devbox when Claude finishes");
					timer = setTimeout(move, reduced() ? 0 : 3000);
				}
			},
			".z-hostchip": [() => menu(s.menu ? null : "machines"), "Machine: move this session"],
			".l-reset": () => { cancel(); Object.assign(s, init()); },
		},
	});
	root.addEventListener("keydown", (e) => {
		if (s.menu && e.key === "Escape") menu(null);
	});
};
