// Demo: close the window and the sessions keep going; pocketd answers `zoes session list` and the notice says when one is done. Draws the sidebar, terminal_view/pane.rs and ui.rs status labels through the kit.
import { appWindow, icon, sidebar, statusLabel, tabStrip, terminal, transcript } from "../ui/kit.js";
import * as fixture from "../ui/fixture.js";
import { canvas, fill, p, stage, wait } from "./lib.js";

export const frames = [{ w: 900, h: 400 }];
const SESSIONS = [
	{ id: "7c1e", title: "Split restore hook", provider: "claude", project: "app-android", ends: 5, then: "done" },
	{ id: "e402", title: "Retry webhooks", provider: "claude", project: "app-hook", ends: 8, then: "needs" },
	{ id: "91af", title: "Draft launch post", provider: "codex", project: "marketing", ends: 11, then: "done" },
];
const WORD = { working: ["working", "text-2"], done: ["done", "success-text"], needs: ["needsYou", "waiting-text"] };

export const init = () => ({ t: 0, open: true });

const now = (s, x) => (s.t >= x.ends ? x.then : "working");

export const view = (s) => {
	const finished = SESSIONS.filter((x) => s.t >= x.ends);
	const last = finished.at(-1);
	const first = now(s, SESSIONS[0]);
	return {
		win: s.open
			? appWindow({
					width: 380,
					height: 400,
					rail: null,
					sidebar: "",
					label: "The Zoes window, open",
					main:
						tabStrip({ tabs: [{ title: "Split restore hook into two files", state: first, selected: true }], tools: false }) +
						fill(transcript([...fixture.CHAT.slice(0, 2), first === "working" ? { kind: "working", model: "Opus 5.5", secs: 48 + s.t } : { kind: "settled", provider: "claude", secs: 53 }], { width: 250 }), true),
				})
			: `<div class="l-closed">${icon("laptop", 22, "text-4")}<b>The window is closed</b><span>Nothing here is running the agents. pocketd is.</span></div>`,
		note: !s.open && last ? `<div class="z-ui z-pop l-notice" role="status"><div class="l-notice-title">${statusLabel(now(s, last))}</div><b>${last.title}</b><span>${last.project}</span></div>` : "",
		term: terminal({
			tabs: [{ label: "zsh", selected: true }],
			lines: [
				[["$ ", "text-3"], "zoes session list"],
				...SESSIONS.map((x) => [x.id.padEnd(6), [WORD[now(s, x)][0].padEnd(10), WORD[now(s, x)][1]], `${x.provider.padEnd(8)}${x.project.padEnd(13)}${x.title}`]),
				[["$ ", "text-3"]],
			],
		}),
		tools: `<button type="button" class="s-btn s-btn-ghost s-btn-small l-toggle">${s.open ? "Close the window" : "Open the window"}</button>`,
	};
};

export const html = (v) => [canvas(900, 400, `<div class="l-split"><div class="l-pane l-winwrap">${p("win", v.win)}${p("note", v.note, "l-over l-note-wrap")}</div><div class="l-pane l-term">${p("term", v.term)}</div></div>`, "l-card")];
export const controls = (v) => `<div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	const ui = stage(root, { state: s, view, on: { ".l-toggle": () => { s.open = !s.open; } } });
	(async () => {
		for (;;) {
			await wait(root, 1000);
			if (!root.isConnected) return;
			s.t = Math.min(s.t + 1, 16);
			if (s.t === 3) { s.open = false; ui.say("The window closed. The sessions kept going."); }
			if (s.t === 16) { ui.draw(); return; }
			ui.draw();
		}
	})();
};
