// Demo: review beside the session. Click a file to switch the diff, click it again to stage it, write a message and commit. Draws git_ui/changes.rs and git_ui/diff.rs through the kit.
import { changesPanel, diffView, icon } from "../ui/kit.js";
import * as fixture from "../ui/fixture.js";
import { canvas, p, stage, typeInto, wait } from "./lib.js";

export const frames = [{ w: 800, h: 430 }];
const MESSAGE = "Split useRestore into readSaved and replay";
const BRANCH = fixture.CHANGES.branch;

const add = (rows) => rows.map((t, i) => ["add", t, null, i + 1]);
const del = (rows) => rows.map((t, i) => ["del", t, i + 1, null]);
const DIFFS = {
	"src/hooks/useRestore.ts": fixture.DIFF,
	"src/hooks/readSaved.ts": {
		path: "src/hooks/readSaved.ts",
		added: 8,
		removed: 0,
		lines: [["hunk", "@@ -0,0 +1,8 @@"], ...add(['import { load, parse, migrate } from "../store";', "", "export function readSaved(id: string) {", "  const raw = load(id);", "  if (!raw) return null;", "  return migrate(parse(raw));", "}", ""])],
	},
	"src/hooks/replay.ts": {
		path: "src/hooks/replay.ts",
		added: 6,
		removed: 0,
		lines: [["hunk", "@@ -0,0 +1,6 @@"], ...add(['import type { Saved } from "./readSaved";', "", "export function replay(term: Terminal, saved: Saved) {", "  term.write(saved.buffer);", "  term.reveal();", "}"])],
	},
	"src/terminal/reveal.ts": {
		path: "src/terminal/reveal.ts",
		added: 2,
		removed: 1,
		lines: [["hunk", "@@ -12,5 +12,6 @@ export function reveal(term: Terminal)"], ["ctx", "export function reveal(term: Terminal) {", 12, 12], ["del", "  term.element.hidden = false;", 13, null], ["add", "  if (!term.element) return;", null, 13], ["add", "  term.element.hidden = false;", null, 14], ["ctx", "}", 14, 15]],
	},
	"src/hooks/legacyRestore.ts": {
		path: "src/hooks/legacyRestore.ts",
		added: 0,
		removed: 5,
		lines: [["hunk", "@@ -1,5 +0,0 @@"], ...del(["export function legacyRestore(term: Terminal) {", '  const saved = migrate(parse(load(term.id)));', "  if (saved) term.write(saved.buffer);", "  term.reveal();", "}"])],
	},
};

export const init = () => ({ files: fixture.CHANGES.changes.map(({ path, status }) => ({ path, status })), staged: [], sel: 0, message: "", commits: 0 });

const order = (s) => [...s.files.filter((f) => s.staged.includes(f.path)), ...s.files.filter((f) => !s.staged.includes(f.path))];

export const view = (s) => {
	const list = order(s);
	const isStaged = (f) => s.staged.includes(f.path);
	const staged = list.filter(isStaged);
	const changes = list.filter((f) => !isStaged(f));
	const at = (f) => list.indexOf(f);
	const mark = (f) => ({ ...f, selected: at(f) === s.sel });
	const current = list[s.sel];
	return {
		panel: changesPanel({ branch: BRANCH, staged: staged.map(mark), changes: changes.map(mark), message: s.message, width: 320 }),
		diff: current
			? diffView(DIFFS[current.path])
			: `<div class="l-empty">${icon("check-seal", 22, "success-text")}<b>No uncommitted changes</b></div>`,
		note: s.commits ? `${s.commits} ${s.commits === 1 ? "commit" : "commits"} on ${BRANCH}.${current ? "" : " You can now push and open a pull request."}` : "Select a file to see its diff. Select it again to stage it.",
		tools: `<button type="button" class="s-btn s-btn-ghost s-btn-small l-stage"${current ? "" : " disabled"}>${current && s.staged.includes(current.path) ? "Unstage file" : "Stage file"}</button><button type="button" class="s-btn s-btn-ghost s-btn-small l-write"${current ? "" : " disabled"}>Write message</button><button type="button" class="s-btn s-btn-primary s-btn-small l-commit"${current && s.message === MESSAGE ? "" : " disabled"}>${s.staged.length ? "Commit" : "Commit all"}</button>${s.commits ? '<button type="button" class="s-btn s-btn-ghost s-btn-small l-reset">Start over</button>' : ""}`,
	};
};

export const html = (v) => [canvas(800, 430, `<div class="l-split">${p("panel", v.panel, "l-pane")}<div class="l-pane l-grow">${p("diff", v.diff)}</div></div>`, "l-card")];
export const controls = (v) => `<p class="l-note" data-part="note">${v.note}</p><div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	let typing = false;
	const stageSel = () => {
		const f = order(s)[s.sel];
		if (!f) return;
		s.staged = s.staged.includes(f.path) ? s.staged.filter((x) => x !== f.path) : [...s.staged, f.path];
		s.sel = order(s).findIndex((x) => x.path === f.path);
	};
	const write = async () => {
		if (typing) return;
		typing = true;
		s.message = "";
		await typeInto(root, MESSAGE, (t) => { s.message = t; ui.draw(); }, { gap: 28 });
		typing = false;
	};
	const commit = () => {
		if (!s.message || typing || !s.files.length) return;
		const gone = s.staged.length ? s.staged : s.files.map((f) => f.path);
		s.files = s.files.filter((f) => !gone.includes(f.path));
		s.staged = [];
		s.sel = 0;
		s.message = "";
		s.commits++;
		ui.say(`Committed ${gone.length} ${gone.length === 1 ? "file" : "files"}`);
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".l-stage": () => stageSel(),
			".l-write": write,
			".z-changes:has(.z-file) .z-write": [write, "Write commit message"],
			".l-commit": commit,
			".z-split.z-ready .z-split-main": commit,
			".l-reset": () => Object.assign(s, init()),
			".z-file": [(i) => { if (s.sel === i) stageSel(); else s.sel = i; }, (i) => order(s)[i].path],
		},
	});
	wait(root, 600).then(() => { if (!s.message && !typing) write(); });
};
