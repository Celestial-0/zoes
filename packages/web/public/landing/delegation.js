// Demo: one chat starts three delegated sessions over MCP; the tool rows stream and the Delegated panel fills. Draws chat/transcript.rs, tool_row.rs and delegated/panel.rs through the kit.
import { transcript } from "../ui/kit.js";
import { delegatedBy, delegatedPanel } from "../ui/delegated.js";
import { canvas, p, stage, wait } from "./lib.js";

export const frames = [{ w: 820, h: 520 }];
const PROMPT = "Split this into three parts and delegate each one to its own session. Use Codex for the tests.";
const TASKS = [
	{ title: "Split useRestore into readSaved and replay", provider: "claude", start: 3, end: 11, result: "Created readSaved.ts and replay.ts. useRestore now only wires them." },
	{ title: "Write tests for replay", provider: "codex", start: 4, end: 14, result: "Added 3 tests for replay. All pass." },
	{ title: "Update the restore docs", provider: "claude", start: 5, end: 9, result: "Rewrote docs/restore.md for the two files." },
];
const END = Math.max(...TASKS.map((t) => t.end)) + 2;

export const init = () => ({ t: 0, open: null });

const clock = (secs) => `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
const phaseOf = (t, s) => (s.t < t.start ? null : s.t < t.end ? "working" : "done");
const rowsOf = (s) => TASKS.map((t) => ({ t, phase: phaseOf(t, s) })).filter((r) => r.phase);
const order = (s) => {
	const rows = rowsOf(s);
	return [...rows.filter((r) => r.phase !== "done"), ...rows.filter((r) => r.phase === "done")];
};

const parent = (s) => {
	const rows = rowsOf(s);
	const steps = [];
	if (s.t >= 2) steps.push({ code: "orchestrator_capabilities" });
	for (const r of rows) steps.push({ code: `delegate_task  ${r.t.provider} · ${r.t.title}` });
	const finished = rows.filter((r) => r.phase === "done").length;
	if (finished) steps.push({ code: `task_status  ${finished} of ${TASKS.length} done` });
	const items = [{ kind: "user", text: PROMPT, time: "10:06" }];
	if (s.t >= 1) items.push({ kind: "text", md: "I'll hand each part to its own session and read what they return." });
	if (steps.length) items.push({ kind: "phase", title: rows.length ? `Delegated ${rows.length} ${rows.length === 1 ? "task" : "tasks"}` : "Used the orchestrator", glyph: "bot", live: finished < TASKS.length, steps });
	if (s.t >= END) items.push({ kind: "text", md: "All three are done. Each came back on its own branch:\n\n- `readSaved` and `replay` are split out\n- `replay` has **3 passing tests**\n- the docs describe both files" }, { kind: "settled", provider: "claude", secs: END * 3 });
	else if (s.t >= 1) items.push({ kind: "working", model: "Opus 5.5", secs: s.t * 3 });
	return transcript(items, { width: 440 });
};

const child = (s) => {
	const t = s.open;
	const phase = phaseOf(t, s);
	const items = [{ kind: "user", text: t.title, time: "10:06" }];
	if (phase === "done") items.push({ kind: "text", md: t.result }, { kind: "settled", provider: t.provider, secs: t.end - t.start });
	else items.push({ kind: "phase", title: "Explored the project", glyph: "search", steps: [{ verb: "Read", file: "src/hooks/useRestore.ts" }] }, { kind: "working", model: t.provider === "codex" ? "GPT 6.3 Astra" : "Opus 5.5", secs: s.t - t.start });
	return delegatedBy("Claude", "10:06") + transcript(items, { width: 440 });
};

export const view = (s) => ({
	chat: s.open == null ? parent(s) : child(s),
	panel: delegatedPanel({ rows: rowsOf(s).map(({ t, phase }) => ({ title: t.title, provider: t.provider, phase, elapsed: clock(Math.min(s.t, t.end) - t.start), selected: s.open === t })) }),
	tools: `<button type="button" class="s-btn s-btn-ghost s-btn-small l-back"${s.open == null ? " disabled" : ""}>Back to the parent chat</button><button type="button" class="s-btn s-btn-ghost s-btn-small l-replay">Run it again</button>`,
});

export const html = (v) => [canvas(820, 520, `<div class="l-split"><div class="l-pane l-bottomless" style="width:540px"><div class="l-fill l-bottom">${p("chat", v.chat)}</div></div><div class="l-pane l-grow">${p("panel", v.panel)}</div></div>`, "l-card")];
export const controls = (v) => `<div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	let run = 0;
	const play = async () => {
		const me = ++run;
		Object.assign(s, init());
		ui.draw();
		for (let t = 1; t <= END && me === run; t++) {
			await wait(root, 1000);
			if (me !== run) return;
			s.t = t;
			ui.draw();
		}
		ui.say("All three delegated sessions finished");
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".z-drow": [(i) => {
				const { t } = order(s)[i];
				s.open = s.open === t ? null : t;
			}, (i) => order(s)[i].t.title],
			".l-back": () => { s.open = null; },
			".l-replay": () => play(),
		},
	});
	play();
};
