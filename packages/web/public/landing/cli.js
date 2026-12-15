// Demo: a terminal types `zoes` commands and the session they start shows up in the sidebar. Draws terminal_view/pane.rs and the sidebar through the kit; the commands and what they print are from /docs/cli.
import { sidebar, terminal } from "../ui/kit.js";
import { canvas, p, stage, typeInto, wait } from "./lib.js";

export const frames = [{ w: 820, h: 360 }];
const ID = "b3d9";
const SCRIPT = [
	{ cmd: "zoes project list", out: ["app-android  ~/code/app-android", "app-hook  ~/code/app-hook"], after: 500 },
	{ cmd: `zoes session create --new-worktree --provider codex --prompt "Fix the flaky login test"`, out: [ID], row: "working", after: 900 },
	{ cmd: `zoes session wait ${ID}`, out: [[["done", "success-text"]]], row: "done", before: 2400, after: 400 },
	{ cmd: `zoes session read ${ID}`, out: ["The login test waited on a fixed delay. It now waits for the session cookie, and all 4 login tests pass."], after: 0 },
];

export const init = () => ({ lines: [], typed: null, row: null });

export const view = (s) => ({
	term: terminal({ external: true, lines: [...s.lines, s.typed == null ? [["$ ", "text-3"]] : [["$ ", "text-3"], s.typed]] }),
	side: sidebar({ projects: [{ name: "app-android", rows: [...(s.row ? [{ title: "Fix the flaky login test", state: s.row, added: s.row === "done" ? 9 : 0, removed: s.row === "done" ? 4 : 0 }] : []), { title: "Add haptics to approval sheet", added: 21, removed: 2 }] }] }),
	tools: '<button type="button" class="s-btn s-btn-ghost s-btn-small l-replay">Run it again</button>',
});

export const html = (v) => [canvas(820, 360, `<div class="l-split"><div class="l-pane l-term">${p("term", v.term)}</div><div class="l-pane l-sidecol">${p("side", v.side)}</div></div>`, "l-card")];
export const controls = (v) => `<div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	let run;
	const play = async () => {
		run?.abort();
		run = new AbortController();
		const { signal } = run;
		Object.assign(s, init());
		ui.draw();
		for (const step of SCRIPT) {
			s.typed = "";
			await typeInto(root, step.cmd, (t) => { s.typed = t; ui.draw(); }, { gap: 24, signal });
			if (signal.aborted) return;
			await wait(root, 350 + (step.before ?? 0));
			if (signal.aborted) return;
			s.lines.push([["$ ", "text-3"], step.cmd], ...step.out);
			s.typed = null;
			if (step.row) s.row = step.row;
			ui.draw();
			await wait(root, step.after);
			if (signal.aborted) return;
		}
		ui.say("The session finished and its reply was read");
	};
	const ui = stage(root, { state: s, view, on: { ".l-replay": () => play() } });
	play();
};
