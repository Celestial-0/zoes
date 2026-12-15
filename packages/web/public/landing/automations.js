// Demo: Run now on an automation, answer the run that needs you, flip the switch. Draws automations/{card,overview,glyph}.rs through the kit (ui/automations.js).
import { appWindow, pageBar } from "../ui/kit.js";
import { automationCard, autoTiles, needCard } from "../ui/automations.js";
import { p, stage, wait } from "./lib.js";

export const frames = [{ w: 840, h: 510 }];

const CARDS = [
	{ name: "Nightly dependency check", provider: "claude", repo: "app-android", trigger: "Weekdays at 02:00", next: "Tomorrow 02:00", folder: "~/code/app-android" },
	{ name: "Summarize overnight failures", provider: "codex", repo: "app-hook", trigger: "Every 1 hour", next: "Today 10:40", folder: "~/code/app-hook" },
];

export const init = () => ({
	cards: [
		{ enabled: true, last: { status: "succeeded", when: "Today 02:00", note: "No outdated packages.", strip: ["succeeded", "succeeded", "failed", "succeeded", "succeeded"] } },
		{ enabled: true, last: { status: "succeeded", when: "Today 09:40", note: "Two failures overnight, both from the OTA rollout.", strip: ["succeeded", "succeeded", "succeeded", "succeeded", "succeeded"] } },
	],
	runs: 9,
});

const waiting = (s) => s.cards.filter((c) => c.last?.status === "waiting").length;

export const view = (s) => ({
	tiles: autoTiles({ active: s.cards.filter((c) => c.enabled).length, total: s.cards.length, week: s.runs, failed: 1, waiting: waiting(s) }),
	need: s.cards[0].last?.status === "waiting" ? needCard({ name: CARDS[0].name, ago: "just now", ask: "Allow Bash? Run pnpm outdated" }) : "",
	cards: CARDS.map((c, i) => automationCard({ ...c, enabled: s.cards[i].enabled, last: s.cards[i].last })).join(""),
	tools: `<button type="button" class="s-btn s-btn-primary s-btn-small l-run" aria-label="Run now · ${CARDS[0].name}"${s.cards[0].last?.status === "running" || waiting(s) ? " disabled" : ""}>Run now</button><button type="button" class="s-btn s-btn-ghost s-btn-small l-allow"${waiting(s) ? "" : " disabled"}>Allow once</button>`,
});

export const html = (v) => [
	appWindow({
		width: 840,
		height: 510,
		rail: "automations",
		sidebar: "",
		label: "The Automations page: two automations, their last runs and what is waiting on you",
		main: pageBar({ crumbs: ["Automations"] }) + `<div class="l-autos">${p("tiles", v.tiles)}${p("need", v.need)}<div class="l-grid2">${p("cards", v.cards, "l-contents")}</div></div>`,
	}),
];
export const controls = (v) => `<div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	const finish = (i, note) => {
		const c = s.cards[i];
		c.last = { status: "succeeded", when: "Today 10:12", note, strip: [...(c.last.strip ?? []).slice(-4), "succeeded"] };
		s.runs++;
		ui.draw();
	};
	const start = async (i) => {
		const c = s.cards[i];
		if (c.last?.status === "running" || c.last?.status === "waiting") return;
		const strip = c.last?.strip ?? [];
		c.last = { status: "running", when: "Today 10:12", note: i === 0 ? "Checking which packages are outdated." : "Reading last night's run logs.", strip };
		ui.draw();
		await wait(root, 2200);
		if (i === 0) {
			c.last = { status: "waiting", when: "Today 10:12", note: "Waiting to run pnpm outdated.", strip };
			ui.draw();
			ui.say("The run needs you: allow pnpm outdated?");
		} else finish(i, "One failure overnight, from the OTA rollout.");
	};
	const allow = async () => {
		const c = s.cards[0];
		if (c.last?.status !== "waiting") return;
		c.last = { ...c.last, status: "running", note: "Checking which packages are outdated." };
		ui.draw();
		await wait(root, 2200);
		finish(0, "Two packages are outdated. Opened a branch with the upgrades.");
		ui.say("The run is done");
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".z-allow-once, .l-allow": [() => allow(), "Allow once"],
			".z-toggle": [(i) => { s.cards[i].enabled = !s.cards[i].enabled; }, (i) => CARDS[i].name],
			".l-run": () => start(0),
			".z-auto-foot .z-button-primary": [(i) => start(i), (i) => `Run now · ${CARDS[i].name}`],
		},
	});
};
