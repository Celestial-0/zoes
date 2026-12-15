// From crates/pocket/src/chat/composer/host_chip.rs (host_chip, host_menu), handoff/view.rs (the Move to another machine modal, the move's status row) and ui.rs (menu_chip, menu_pick, modal).
import { cls, esc, icon } from "./base.js";
import { machineGlyph } from "./sidebar.js";
import { spinner } from "./status.js";

/** host_chip.rs `host_chip`: the machine's glyph and name in a chip on the composer's bar. */
export const hostChip = (machine, open = false) =>
	`<span class="${cls("z-chip z-hostchip", open && "z-on")}">${machineGlyph(machine, 14)}<b>${esc(machine.name)}</b></span>`;

/**
 * host_menu: "Move to", every machine with the current one checked, then "Add a machine…". While the agent works,
 * picking a machine asks "{agent} is still working." with "Stop it and move now ⏎" and "Move when it finishes".
 * @example hostMenu({ machines: [{ name: "This Mac" }, { name: "devbox", icon: "server", color: "host-1" }], current: "This Mac" })
 */
export const hostMenu = ({ machines = [], current, asking, add = true } = {}) => {
	if (asking)
		return `<div class="z-ui z-pop z-menu z-host-menu"><div class="z-menu-label">Move to ${esc(asking.machine)}</div><div class="z-ask">${esc(asking.agent)} is still working.</div><div class="z-menu-row z-pick">${icon("bolt", 14, "text-2")}<span class="z-grow">Stop it and move now ⏎</span></div><div class="z-menu-row z-pick">${icon("clock", 14, "text-2")}<span class="z-grow">Move when it finishes</span></div><div class="z-menu-divider"></div><div class="z-menu-row z-other">${icon("arrow-left", 14, "text-2")}<span class="z-grow">Other machines</span></div></div>`;
	return `<div class="z-ui z-pop z-menu z-host-menu"><div class="z-menu-label">Move to</div>${machines
		.map((m) => `<div class="${cls("z-menu-row z-pick", m.name === current && "z-here")}">${machineGlyph(m, 14)}<span class="z-grow z-truncate">${esc(m.name)}</span><span class="z-check">${m.name === current ? icon("check", 14) : ""}</span></div>`)
		.join("")}${add ? `<div class="z-menu-divider"></div><div class="z-menu-row">${icon("plus", 14, "text-2")}<span class="z-grow">Add a machine…</span></div>` : ""}</div>`;
};

/** view.rs: a destination row, its name with a status dot, a line under it; `sub` reads "Connected · devbox:~/code". */
const dest = (m, chosen) =>
	`<div class="${cls("z-dest", chosen && "z-on")}">${machineGlyph(m, 16)}<div class="z-grow"><div class="z-dname">${esc(m.name)}<i class="z-dot" style="--s:6px;background:var(--z-${m.online === false ? "text-5" : "success"})"></i></div><div class="z-dsub2">${esc(m.sub ?? "")}</div></div><span class="z-radio${chosen ? " z-on" : ""}"></span></div>`;

/**
 * handoff/view.rs: "Move to another machine", what the move does, the "To" list, the worktree field on the target and Cancel / "Move to {name}".
 * @example handoffModal({ agent: "Claude", project: "app-android", worktree: "refactor-restore-hook", machines: [{ name: "devbox", icon: "server", color: "host-1", sub: "Has app-android" }], chosen: "devbox" })
 */
export const handoffModal = ({ agent = "Claude", project = "app-android", worktree = "refactor-restore-hook", machines = [], chosen } = {}) => {
	const to = machines.find((m) => m.name === chosen);
	return `<div class="z-ui z-pop z-sheet z-handoff" role="dialog" aria-modal="true" aria-label="Move to another machine"><div class="z-handoff-head"><b>Move to another machine</b><span class="z-x">${icon("x", 14, "text-3")}</span></div><p>${esc(agent)} stops its current turn, then carries this conversation and your changes over and picks up there. The folder here stays until you delete it.</p><div class="z-field-label">To</div><div class="z-dests">${machines.map((m) => dest(m, m.name === chosen)).join("")}</div>${
		to ? `<div class="z-field-label">New worktree on ${esc(to.name)}</div><div class="z-field">${icon("folder", 13, "text-3")}<span class="z-mono">${esc(worktree)}</span></div><div class="z-field-hint">From the ${esc(project)} already in ${esc(to.sub?.replace(/^Has /, "") ? `~/code/${project}` : "")}.</div>` : ""
	}<div class="z-handoff-foot"><span class="z-button z-button-secondary z-button-large">Cancel</span><span class="${cls("z-button z-button-primary z-button-large", !to && "z-dim")}">${to ? `Move to ${esc(to.name)}` : "Move"}</span></div></div>`;
};

/** view.rs move status: "Moving to devbox…" with the spinner. */
export const moveStatus = (name, done = false) =>
	`<div class="z-ui z-movestatus">${done ? icon("check", 13, "success-text") : spinner(13, "text-3")}<span>${done ? `Moved to ${esc(name)}` : `Moving to ${esc(name)}…`}</span></div>`;
