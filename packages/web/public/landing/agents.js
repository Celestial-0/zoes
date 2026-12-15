// Demo: pick an agent, start a session, watch it land in the sidebar on its own worktree. Draws sidebar/aside.rs, modals/new_session/page.rs and chat/composer.rs through the kit.
import { BRANDS, composerFooter, composer, newSession, providerIcon, seal, sidebar, spinner, tabStrip, transcript } from "../ui/kit.js";
import { desk, dock, fill, p, stage, typeInto, wait } from "./lib.js";

export const frames = [{ w: 920, h: 440 }];
export const above = true;
const IDS = Object.keys(BRANDS);
const MODEL = { claude: "Opus 5.5" };
const TASKS = [
	{ title: "Retry webhook deliveries", branch: "feat/webhook-retry", prompt: "Retry failed webhook deliveries with backoff" },
	{ title: "Fix the flaky login test", branch: "fix/flaky-login", prompt: "Fix the flaky login test" },
	{ title: "Add dark mode to settings", branch: "feat/dark-mode", prompt: "Add a dark mode switch to Settings" },
	{ title: "Sort the downloads folder", branch: "chore/sort-downloads", prompt: "Write a script that sorts the downloads folder" },
];
const STEPS = ["Fetching latest changes", "Creating git worktree", "Copying configuration", "Setting up", "Starting agent"];
const BASE = [
	{ title: "Crash on resume after OTA", state: "done", added: 84, removed: 51 },
	{ title: "Add haptics to approval sheet", added: 21, removed: 2 },
];

export const init = () => ({ agent: "claude", text: TASKS[0].prompt, phase: "idle", step: 0, n: 0, made: [] });

const task = (s) => TASKS[s.n % TASKS.length];
const model = (s) => MODEL[s.agent] ?? BRANDS[s.agent].short;

const steps = (s) =>
	`<ol class="l-steps" aria-label="Creating worktree">${STEPS.map((t, i) => `<li class="${i < s.step ? "l-done" : i === s.step ? "l-now" : ""}">${i < s.step ? seal(14) : i === s.step ? spinner(14, "mention") : '<span class="l-ring"></span>'}${t}</li>`).join("")}</ol>`;

const main = (s) => {
	if (s.phase === "running") {
		const t = s.made[0];
		return (
			tabStrip({ tabs: [{ title: t.title, state: "working", selected: true }, { panel: "changes" }] }) +
			fill(transcript([{ kind: "user", text: t.prompt, time: "10:12" }, { kind: "working", model: t.model, secs: 6 }], { width: 560 }), true) +
			dock(composer({ state: "working", provider: t.agent, model: t.model, pills: true, width: 560 }) + composerFooter({ branch: t.branch, hint: "Working · esc to stop" }))
		);
	}
	const page = newSession({ machine: { name: "This Mac" }, project: "app-android", checkout: "worktree", branch: "main", text: s.text, caret: s.phase === "idle", provider: s.agent, model: model(s) });
	return `<div class="l-center">${page}${s.phase === "creating" ? steps(s) : ""}</div>`;
};

export const view = (s) => ({
	side: sidebar({ width: 232, inbox: 0, projects: [{ name: "app-android", rows: [...s.made.map((m, i) => ({ title: m.title, state: "working", selected: s.phase === "running" && i === 0, added: m.added, removed: m.removed })), ...BASE] }] }),
	main: main(s),
	picker: IDS.map((id) => `<button type="button" class="l-agent" aria-pressed="${id === s.agent}" title="${BRANDS[id].name}">${providerIcon(id, 16, "text-2")}<span>${BRANDS[id].short}</span></button>`).join(""),
	cta: `<button type="button" class="s-btn s-btn-primary l-start"${s.phase === "creating" ? " disabled" : ""}>Start in a new worktree</button>`,
});

export const html = (v) => [
	desk({ w: 920, h: 440, label: "The Zoes sidebar and the new session page. Starting a session adds it to the sidebar under its project, on its own worktree.", side: p("side", v.side), main: p("main", v.main, "l-main") }),
];

export const controls = (v) => `<div class="l-picker" role="group" aria-label="Agent">${p("picker", v.picker)}</div><div class="l-cta">${p("cta", v.cta)}<span class="l-note">Each session gets its own branch and its own copy of the files.</span></div>`;

export const mount = (root) => {
	const s = init();
	let busy = false;
	let typing;
	const retype = async () => {
		typing?.abort();
		typing = new AbortController();
		const text = task(s).prompt;
		s.text = "";
		await typeInto(root, text, (t) => { s.text = t; ui.draw(); }, { gap: 22, signal: typing.signal });
	};
	const pick = (id) => {
		s.agent = id;
		s.phase = "idle";
		ui.draw();
		retype();
	};
	const start = async () => {
		if (busy) return;
		busy = true;
		typing?.abort();
		s.text = task(s).prompt;
		s.phase = "creating";
		for (s.step = 0; s.step < STEPS.length; s.step++) {
			ui.draw();
			await wait(root, 620);
		}
		const t = task(s);
		s.made.unshift({ ...t, agent: s.agent, model: model(s), added: 0, removed: 0 });
		s.made.length = Math.min(s.made.length, 3);
		s.phase = "running";
		s.n++;
		ui.draw();
		ui.say(`${BRANDS[s.agent].name} started in a new worktree on ${t.branch}`);
		busy = false;
		await wait(root, 2200);
		if (s.phase === "running" && s.made[0]) { s.made[0].added = 12; s.made[0].removed = 3; ui.draw(); }
	};
	const ui = stage(root, {
		state: s,
		view,
		on: { ".l-agent": (i) => !busy && pick(IDS[i]), ".l-start": () => start(), ".z-new-session .z-send": [() => start(), "Start in a new worktree"] },
	});
	retype();
};
