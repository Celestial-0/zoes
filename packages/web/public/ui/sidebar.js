// From crates/pocket/src/sidebar/aside.rs, sidebar/header.rs, sidebar/machine_menu.rs, sidebar.rs (tree_label), spaces.rs and crates/ui/src/ui.rs (sidebar_row, repo_row, repo_tile, worktree_row, trigger_field, meta_diff).
import { cls, esc, icon, kbd, markLetter } from "./base.js";
import { countBadge, metaDiff, statusGlyph, sweep } from "./status.js";

/**
 * A session row is labelled by its title (`tree_label`); the branch is only its tooltip.
 * @throws when `title` looks like a branch ("fix/restore-handoff"): pass the session's title.
 */
const title = (t) => {
	if (/^[\w.-]+\/[\w./-]+$/.test(t)) throw new Error(`Sidebar row "${t}" is a branch; a row shows the session's title`);
	return t;
};

/** `ui::repo_tile`: radius round(size*0.27), one letter at half the size, SEMIBOLD TEXT_2 on FILL_3 with an inset ring. */
export const repoTile = (name, size = 20, selected = false) =>
	`<span class="${cls("z-tile", selected && "z-on")}" style="--s:${size}px;--r:${Math.round(size * 0.27)}px;--f:${Math.round(size * 0.5)}px">${esc(markLetter(name))}</span>`;

/**
 * A machine's glyph: This Mac is "laptop"; a host is "server" (or the icon it was given) in its colour, else TEXT_2 (machine_menu.rs).
 * `color` is a host swatch token, `host-1` … `host-7` (ACCENT_SWATCHES by position).
 */
export const machineGlyph = ({ icon: glyph = "laptop", color } = {}, size = 14) => icon(glyph, size, color ?? "text-2");

/** sidebar/machine_menu.rs: the pill heading the sidebar, h 28, 13px SEMIBOLD, chevron-down 11 TEXT_3. */
export const machinePill = (machine = { name: "This Mac" }, open = false) =>
	`<span class="${cls("z-machine-pill", open && "z-on")}">${machineGlyph(machine)}<span class="z-truncate">${esc(machine.name)}</span>${icon("chevron-down", 11, "text-3")}</span>`;

const row = ({ title: t, kind = "worktree", state, added, removed, selected }) => {
	const lead = statusGlyph(state) || icon(kind === "local" ? "laptop" : kind === "thread" ? "terminal" : "worktree", 13, selected ? "text-2" : "text-4");
	const label = state === "working" ? sweep(title(t), { base: selected ? "text" : "text-body" }) : esc(title(t));
	const stats = kind === "worktree" && added != null ? metaDiff(added, removed, 11) : "";
	return `<div class="${cls("z-row z-wt", selected && "z-on", state === "done" && "z-done")}"><span class="z-slot">${lead}</span><span class="z-truncate z-grow">${label}</span>${stats}</div>`;
};

const project = ({ name, emoji, open = true, rows = [] }) =>
	`<div class="z-row z-proj">${emoji ? `<span class="z-slot">${esc(emoji)}</span>` : repoTile(name)}<span class="z-truncate z-grow">${esc(name)}</span></div>${open ? `<div class="z-rows">${rows.map(row).join("")}</div>` : ""}`;

const head = (label, tools) =>
	`<div class="z-section-head"><span class="z-grow">${label}</span>${tools.map((g) => `<span class="z-head-btn">${icon(g, 14)}</span>`).join("")}</div>`;

/**
 * The sidebar column (272 wide by default): title row with the machine pill and inbox, "Search all machines",
 * optional THREADS, PROJECTS and the project tree. Row `state` is needs, working, done or failed; `kind` is worktree, local or thread.
 * @example sidebar({ inbox: 1, projects: [{ name: "app-android", rows: [{ title: "Fix stale terminal reveal", state: "working", added: 42, removed: 17, selected: true }] }] })
 */
export const sidebar = ({ width = 272, machine = { name: "This Mac" }, inbox = 0, keys = "⌘K", threads, projects = [], empty } = {}) =>
	`<aside class="z-side" style="--sw:${width}px">
<div class="z-side-top"><span class="z-head-toggle">${icon("sidebar-collapse", 17, "text-2")}</span>${machinePill(machine)}<span class="z-grow"></span><span class="z-inbox">${icon("inbox", 17, "text-2")}${inbox ? countBadge(inbox) : ""}</span></div>
<div class="z-search">${icon("search", 15, "text-3")}<span class="z-grow">Search all machines</span><span class="z-search-keys">${esc(keys)}</span></div>
${threads ? `${head("THREADS", ["plus"])}<div class="z-rows">${threads.map((t) => row({ kind: "thread", ...t })).join("")}</div>` : ""}
${head("PROJECTS", ["search", "arrow-down-wide-narrow", "folder-plus"])}
${empty ? emptyMachine(machine.name) : `<div class="z-tree">${projects.map(project).join("")}</div>`}
</aside>`;

/** aside.rs `empty_space`: a machine with no projects yet. */
export const emptyMachine = (name) =>
	`<div class="z-side-empty">${icon("folder", 22, "text-4")}<b>No projects on ${esc(name)} yet</b><span>Open a folder that's already there, or clone a repository onto it.</span><div><span class="z-button z-button-secondary z-small">Open folder…</span><span class="z-button z-button-secondary z-small">Clone…</span></div></div>`;

/**
 * machine_menu.rs: All machines, the machines (⌃⌘1…), then Manage machines…; the current one is checked, offline ones at 45%.
 * @example machineMenu({ current: "devbox", machines: [{ name: "This Mac" }, { name: "devbox", icon: "server", color: "host-1" }] })
 */
export const machineMenu = ({ machines = [], current } = {}) =>
	`<div class="z-ui z-pop z-menu z-machine-menu">${menuPick(icon("layout-grid", 14, "text-2"), "All machines", "⌃⌘0", current == null)}<div class="z-menu-divider"></div>${machines
		.map((m, i) => menuPick(machineGlyph(m), m.name, `⌃⌘${i + 1}`, current === m.name, m.offline))
		.join("")}<div class="z-menu-divider"></div><div class="z-menu-row">${icon("settings", 14, "text-2")}<span class="z-grow">Manage machines…</span></div></div>`;

const menuPick = (lead, label, keys, chosen, offline) =>
	`<div class="${cls("z-menu-row", offline && "z-offline")}">${lead}<span class="z-grow z-truncate">${esc(label)}</span>${kbd(keys)}<span class="z-check">${chosen ? icon("check", 14) : ""}</span></div>`;
