// From ZoesKit FeatureSessions/UpNextSections.swift, FeatureChat/{ChatHeader,PermissionCard}.swift and NotificationService/NotificationService.swift.
import { appWindow, composer, composerFooter, permissionCard, phone, phoneChat, phoneSessions, tabStrip, transcript } from "../ui/kit.js";
import { PHONE, PROJECTS } from "../ui/fixture.js";
import { askLine, pushBanner } from "../ui/push.js";
import { dock, fill, p, stage, wait } from "./lib.js";

const desktop = { w: 620, h: 542, max: 720, grow: true };
export const frames = [
	{ w: 393, h: 852, max: 250, phone: true },
	desktop,
];
const sessions = Object.fromEntries(PROJECTS.flatMap((project) => project.rows.map((row) => [row.title, row])));
const withBranch = (row) => ({ ...row, meta: [row.meta[0], sessions[row.title].branch] });
const [request, ...others] = PHONE.upNext.map(withBranch);
const { ask: ASK, title, provider, meta } = request;
const session = { title, provider, meta };
const model = "GPT 6.3 Astra";
const prompt = "Fix the stale terminal reveal after a restore.";
const reply = "I'll trace where a restored terminal gets revealed, then test the fix.";
const exploration = { kind: "phase", title: "Explored the project", glyph: "search", steps: [{ verb: "Read", file: "src/terminal/reveal.ts" }, { verb: "Find", text: "reveal" }] };

export const init = () => ({ phase: "idle", banner: false, leaving: false, chat: false, replying: false, feedback: "" });

const waiting = (s) => s.phase === "idle" || s.phase === "pushed";

const phoneScreen = (s) => {
	if (s.chat) return phoneChat({ ...sessions[title], ask: ASK, prompt, reply, phase: exploration.title, steps: exploration.steps.length, replying: s.replying });
	const working = s.phase === "approved" ? [{ ...session, status: "working" }] : [];
	const recent = s.phase === "done" || s.phase === "denied" ? [{ ...session, ago: "now" }] : [];
	const screen = phoneSessions({
		mac: PHONE.mac,
		projects: PROJECTS.map((p) => p.name),
		upNext: waiting(s) ? [request, ...others] : others,
		working: [...working, ...PHONE.working.map(withBranch)],
		recent: [...recent, ...PHONE.recent.map(withBranch)],
	});
	return screen + (s.banner ? pushBanner({ interactive: true, title, place: meta.join(" · "), line: askLine("run", ASK), leaving: s.leaving }) : "");
};

const chat = (s) => {
	const base = [
		{ kind: "user", text: prompt, time: "10:04" },
		{ kind: "text", md: reply },
		exploration,
	];
	if (waiting(s)) return base;
	if (s.feedback) return [...base, { kind: "user", text: s.feedback, time: "10:05" }];
	if (s.phase === "denied") return [...base, { kind: "text", md: "Understood, I won't run the tests. Tell me what to do instead." }];
	if (s.phase === "approved") return [...base, { kind: "phase", title: "Executing a command", glyph: "terminal", live: true, steps: [{ text: "Run the restore tests", state: "running" }] }, { kind: "working", model, secs: 9 }];
	return [...base, { kind: "phase", title: "Ran a command", glyph: "terminal", steps: [{ text: "Run the restore tests" }] }, { kind: "text", md: "All **3 restore tests** pass." }, { kind: "settled", provider: "codex", secs: 14 }];
};

const desktopChat = (s) => {
	const working = s.phase === "approved";
	const state = waiting(s) ? "needs" : working ? "working" : "idle";
	const input = waiting(s)
		? permissionCard({ who: "Codex", target: ASK })
		: composer({ provider, model, state });
	const hint = waiting(s) ? "Answer the request above to continue" : working ? "Working · esc to stop" : "";
	return appWindow({
		width: desktop.w,
		height: desktop.h,
		rail: false,
		label: `The desktop session for ${title}`,
		main: tabStrip({ tabs: [{ title, state, selected: true }] }) +
			fill(transcript(chat(s)), true) +
			dock(input + composerFooter({ branch: meta[1], hint })),
	});
};

export const view = (s) => ({
	screen: phone({ screen: phoneScreen(s), label: s.chat ? `Permission request in ${title}` : "Zoes sessions on iPhone" }),
	desk: desktopChat(s),
	tools: `<button type="button" class="s-btn s-btn-primary s-btn-small l-approve"${waiting(s) ? "" : " disabled"}>Approve on the phone</button><button type="button" class="s-btn s-btn-ghost s-btn-small l-deny"${waiting(s) ? "" : " disabled"}>Deny</button><button type="button" class="s-btn s-btn-ghost s-btn-small l-reset">Start over</button>`,
});

export const html = (v) => [p("screen", v.screen), p("desk", v.desk)];
export const controls = (v) => `<div class="l-tools">${p("tools", v.tools)}</div>`;

export const mount = (root) => {
	const s = init();
	let run = 0;
	const openChat = () => {
		run++;
		s.banner = false;
		s.chat = true;
	};
	const push = async () => {
		const me = ++run;
		await wait(root, 1400);
		if (me !== run || s.phase !== "idle") return;
		s.phase = "pushed";
		s.banner = true;
		s.leaving = false;
		ui.draw();
		ui.say(`${title} wants to run ${ASK}`);
		await wait(root, 4200);
		if (me !== run) return;
		s.leaving = true;
		ui.draw();
		await wait(root, 420);
		if (me === run) { openChat(); ui.draw(); }
	};
	const answer = async (ok) => {
		if (!waiting(s)) return;
		const me = ++run;
		s.banner = false;
		s.chat = false;
		s.phase = ok ? "approved" : "denied";
		ui.draw();
		ui.say(ok ? "Approved. The desktop session resumed." : s.feedback ? "Denied with feedback." : "Denied.");
		if (!ok) return;
		await wait(root, 3000);
		if (me === run) { s.phase = "done"; ui.draw(); }
	};
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".z-push, .z-irow:has(+ .z-iask)": [openChat, `Open ${title}`],
			".z-ichat .z-iround:first-child": [() => { s.chat = s.replying = false; }, "Sessions"],
			".z-ireply": () => {
				s.replying = true;
				ui.draw();
				root.querySelector(".z-ifeedback").focus({ preventScroll: true });
			},
			".z-isend": () => {
				s.feedback = root.querySelector(".z-ifeedback").value.trim();
				answer(false);
			},
			".z-iprimary, .l-approve": () => answer(true),
			".z-ibtn:not(.z-iprimary), .l-deny": [() => answer(false), "Deny"],
			".l-reset": () => { Object.assign(s, init()); push(); },
		},
	});
	root.addEventListener("input", (event) => {
		if (event.target.matches(".z-ifeedback")) root.querySelector(".z-isend").disabled = !event.target.value.trim();
	});
	push();
};
