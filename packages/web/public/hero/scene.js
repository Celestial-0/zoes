// The hero's live Zoes: sessions on three machines, drawn with the kit as the desktop window and the iPhone.
// Pure, so Hero.astro renders a frame at build time and hero.js renders the same state in the browser.
import { appWindow, sidebar, tabStrip, transcript, composer, composerFooter, machineMenu, palette, phone, phoneSessions, icon, BRANDS, WORDS, PLACEHOLDER } from "../ui/kit.js";
import { MACHINES, PROJECTS, CHAT } from "../ui/fixture.js";
import { pushBanner, askLine } from "../ui/push.js";

/** wide: the window with its sidebar; one: a narrow window showing the session list or one conversation at a time. */
export const SIZES = { wide: [1440, 900], one: [420, 760] };
/** The beat Hero.astro draws: Codex has just asked to run its tests and the phone has the push. */
export const PHOTO = 8.6;

const MODEL = { claude: "Opus 5.5", codex: "GPT 6.3 Astra" };
const ALL = { name: "All machines", icon: "layout-grid" };
const MAC = MACHINES[0].name;
const fixture = Object.fromEntries(PROJECTS.flatMap((p) => p.rows.map(({ selected, ...r }) => [r.title, { ...r, project: p.name }])));

const session = (id, title, extra) => ({ id, machine: MAC, kind: "worktree", items: [], base: 0, since: 0, ...fixture[title], title, ...extra });
const user = (id, text, time = "10:04") => ({ kind: "user", id, text, time });
const text = (id, md) => ({ kind: "text", id, md });
const phase = (id, steps, live = false) => ({ kind: "phase", id, steps, live });
const settled = (provider, secs, id = "s") => ({ kind: "settled", id, provider, secs });
const end = (files, added, removed, worked, time, id = "e") => ({ kind: "end", id, files, added, removed, worked, time });

/** Every session at the start of the hero's story. */
export const initial = () => ({
	t: 0,
	machine: MAC,
	sel: "restore",
	banner: null,
	awake: false,
	pane: "chat",
	menu: false,
	palette: null,
	draft: "",
	drafts: {},
	sessions: [
		session("restore", "Split restore hook into two files", { items: [{ ...CHAT[0], id: "u" }, { ...CHAT[1], id: "x" }], base: 21 }),
		session("stale", "Fix stale terminal reveal", {
			state: "working",
			base: 40,
			ask: { tool: "Bash", ask: "run", target: "pnpm test --filter app-android" },
			items: [
				user("u", "The terminal still shows the old buffer after a restore. Find out why and fix it.", "10:02"),
				text("x", "I'll trace where a restored terminal gets revealed, then test the fix."),
				phase("p1", [{ verb: "Read", file: "src/terminal/reveal.ts" }, { verb: "Find", text: "reveal(" }]),
			],
		}),
		session("ota", "Crash on resume after OTA", {
			ago: "22m",
			items: [
				user("u", "The app crashes when it resumes after an OTA update.", "09:38"),
				settled("codex", 212),
				text("x", "Fixed. The resume path read the bundle before the update finished swapping it, so it now waits for the swap."),
				end(3, 84, 51, 212, "09:42"),
			],
		}),
		session("rn", "Upgrade to RN 0.81", {
			ago: "35m",
			items: [user("u", "Upgrade to React Native 0.81.", "09:25"), phase("p1", [{ code: "pnpm install", state: "failed" }]), text("x", "The install failed on a peer dependency, so I stopped before changing any code.")],
		}),
		session("haptics", "Add haptics to approval sheet", {
			items: [user("u", "Add a light haptic when the approval sheet opens.", "09:10"), settled("claude", 48), text("x", "Added a light impact when the sheet appears, and none when it's dismissed."), end(2, 21, 2, 48, "09:11")],
		}),
		session("keyboard", "Fix keyboard inset", {
			project: "app-ios",
			base: 64,
			ask: { tool: "Bash", ask: "run", target: "xcodebuild test -scheme App" },
			items: [user("u", "The keyboard covers the composer on iPad. Fix the inset.", "09:58"), phase("p1", [{ verb: "Read", file: "Sources/Chat/ComposerView.swift" }, { verb: "Read", file: "Sources/Chat/KeyboardInset.swift" }, { verb: "Edited", file: "Sources/Chat/KeyboardInset.swift", added: 9, removed: 4 }])],
		}),
		session("webhook", "Retry webhook deliveries", {
			project: "app-hook",
			base: 95,
			items: [user("u", "Retry failed webhook deliveries with backoff.", "10:01"), text("x", "I'll add the retry in the delivery worker and keep the dead-letter table for what still fails."), phase("p1", [{ verb: "Read", file: "src/deliver.ts" }, { verb: "Edited", file: "src/deliver.ts", added: 33, removed: 4 }])],
		}),
		session("launch", "Draft launch post", {
			project: "marketing",
			kind: "local",
			branch: "main",
			base: 30,
			items: [user("u", "Draft the launch post from the changelog.", "10:03"), phase("p1", [{ verb: "Read", file: "CHANGELOG.md" }], true)],
		}),
		session("e2e", "Run the e2e suite on Android 15", {
			machine: "devbox",
			project: "app-android",
			provider: "codex",
			state: "working",
			branch: "test/e2e-android-15",
			base: 312,
			items: [user("u", "Run the e2e suite on the Android 15 emulator and fix what breaks.", "09:59"), phase("p1", [{ code: "./gradlew connectedAndroidTest" }], true)],
		}),
		session("gradle", "Bump Gradle to 8.14", {
			machine: "devbox",
			project: "app-android",
			provider: "claude",
			state: "done",
			branch: "chore/gradle-814",
			added: 6,
			removed: 6,
			items: [user("u", "Bump Gradle to 8.14 and fix the deprecations.", "09:30"), settled("claude", 131), text("x", "Bumped the wrapper and replaced the two deprecated calls. The build is clean."), end(2, 6, 6, 131, "09:33")],
		}),
	],
});

export const find = (s, id) => s.sessions.find((x) => x.id === id);
const at = (s, id, item) => find(s, id).items.find((i) => i.id === item);

/** A step finished: Edit reads Edited once done (tool_row.rs). */
const finish = (st) => {
	if (st.state === "running") st.state = "ok";
	if (st.verb === "Edit") st.verb = "Edited";
};

/** Starts `item`'s next step, settling the one before. */
const step = (id, item, st) => (s) => {
	const p = at(s, id, item);
	p.steps.forEach(finish);
	p.steps.push({ ...st, state: "running" });
};
const settle = (id, item) => (s) => {
	const p = at(s, id, item);
	p.live = false;
	p.steps.forEach(finish);
};
const add = (id, item) => (s) => find(s, id).items.push(structuredClone(item));
const set = (id, patch) => (s) => Object.assign(find(s, id), patch);
const tasks = (states) => (s) => {
	at(s, "restore", "t").items.forEach((it, i) => (it.state = states[i]));
};

/** `secs` the session has worked by `t` (virtual seconds). */
export const worked = (x, t) => (x.state === "needs" ? x.base : x.base + Math.max(0, Math.floor(t - x.since)));

/** sessions.astro "Seen": the selected session's conversation is on screen. */
const seen = (s, id) => s.sel === id && s.pane === "chat";

/** Opens `id`'s conversation, which marks a Done or Failed turn seen. Each session keeps its own draft. */
export const open = (s, id) => {
	s.drafts[s.sel] = s.draft;
	s.sel = id;
	s.pane = "chat";
	s.draft = s.drafts[id] ?? "";
	const x = find(s, id);
	if (x.state === "done" || x.state === "failed") x.state = "idle";
};

/** The agent ended its turn: the live row folds into "{who} worked for …", then the reply and the end row. A turn that ends while seen goes Idle; else Done, and the phone gets the push for a few seconds. */
export const done = (id, reply, files, added, removed, time) => (s) => {
	const x = find(s, id);
	const secs = worked(x, s.t);
	x.items.forEach((i) => i.kind === "phase" && settle(id, i.id)(s));
	const n = x.items.length;
	x.items.push(settled(x.provider, secs, `s${n}`), text(`x${n}`, reply), ...(files ? [end(files, added, removed, secs, time, `e${n}`)] : []));
	Object.assign(x, { state: seen(s, id) ? "idle" : "done", ago: "now", added: x.added ?? added, removed: x.removed ?? removed });
	if (x.state === "done") Object.assign(s, { banner: { id, kind: "done", until: s.t + 4.2 }, awake: true });
};

/** Needs you → working again (agent.go `Unblocked`), the ask answered. */
export const answer = (id, allow) => (s) => {
	const x = find(s, id);
	if (x.state !== "needs") return;
	const { target } = x.ask;
	x.state = "working";
	x.since = s.t;
	x.base = worked(x, s.t);
	x.items.push(allow ? phase(`a${x.items.length}`, [{ code: target, state: "running" }], true) : text(`a${x.items.length}`, `Understood, I won't run \`${target}\`. I'll check the change by reading the tests instead.`));
	if (s.banner?.id === id) s.banner.leaving = true;
};

/** The visitor sends `prompt` from the composer; the agent reads the project, then says what this window is. */
export const send = (id, prompt) => (s) => {
	const x = find(s, id);
	x.items.push(user(`m${x.items.length}`, prompt, "10:08"));
	Object.assign(x, { state: "working", base: live(x) ? worked(x, s.t) : 0, since: s.t });
};
export const explore = (id) => (s) => {
	const x = find(s, id);
	x.items.push(phase(`r${x.items.length}`, [{ verb: "Read", file: "README.md", state: "running" }], true));
};
export const DEMO_REPLY = "This window is drawn from Zoes' own source for zoes.dev, so no agent runs here. Download Zoes to send that to Claude Code, Codex or eight more agents on your own machine.";

const needs = (id) => (s) => {
	const x = find(s, id);
	x.base = worked(x, s.t);
	x.state = "needs";
	s.banner = { id, kind: "needs" };
	s.awake = true;
};

/** The story, in virtual seconds: three agents work, Codex asks and the phone gets the push, the webhook session finishes in the background and pushes, the turn on screen ends Idle. A beat may name the session it plays, so a visitor's follow-up can take over. */
export const BEATS = [
	[1.2, add("restore", phase("p1", [], true)), "restore"],
	[1.2, step("restore", "p1", { verb: "Read", file: "src/hooks/useRestore.ts" }), "restore"],
	[2.0, step("restore", "p1", { verb: "Find", text: "useRestore" }), "restore"],
	[2.8, step("restore", "p1", { verb: "Read", file: "src/terminal/reveal.ts" }), "restore"],
	[3.6, settle("restore", "p1"), "restore"],
	[4.2, add("restore", phase("p2", [], true)), "restore"],
	[4.2, step("restore", "p2", { verb: "Edit", file: "src/hooks/useRestore.ts", added: 12, removed: 31 }), "restore"],
	[5.2, step("restore", "p2", { verb: "Create", file: "src/hooks/readSaved.ts" }), "restore"],
	[6.0, settle("restore", "p2"), "restore"],
	[6.6, needs("stale")],
	[7.2, add("restore", { kind: "tasks", id: "t", items: CHAT[4].items.map((i) => ({ ...i })) }), "restore"],
	[7.8, add("restore", phase("p3", [], true)), "restore"],
	[7.8, step("restore", "p3", { verb: "Create", file: "src/hooks/replay.ts" }), "restore"],
	[10.6, (s) => s.banner && (s.banner.leaving = true)],
	[11.2, (s) => s.banner?.leaving && (s.banner = null)],
	[11.6, settle("restore", "p3"), "restore"],
	[11.6, tasks(["done", "done", "active"]), "restore"],
	[12.2, add("restore", phase("p4", [], true)), "restore"],
	[12.2, step("restore", "p4", { code: "pnpm test --filter app-android restore" }), "restore"],
	[12.8, done("webhook", "Failed deliveries now retry five times with exponential backoff, then land in the dead-letter table.", 2, 33, 4, "10:07"), "webhook"],
	[15.2, tasks(["done", "done", "done"]), "restore"],
	[15.6, done("restore", "Split it in two, and all 3 restore tests pass.\n\n- `readSaved` loads and migrates the saved state\n- `replay` writes the buffer, then reveals the terminal", 4, 42, 17, "10:06"), "restore"],
	[24.0, (s) => (s.awake = false)],
];

/** Codex's ask goes unanswered on the phone until here, unless the visitor answers first. */
export const AUTO_ANSWER = [10.4, answer("stale", true)];

/** The state at `t`, with every beat up to it applied. */
export const stateAt = (t, beats = [...BEATS, AUTO_ANSWER]) => {
	const s = initial();
	for (const [when, beat] of beats.toSorted((a, b) => a[0] - b[0])) {
		if (when > t) break;
		s.t = when;
		beat(s);
	}
	s.t = t;
	return s;
};

/** rows.rs `phase_title`, from the steps so far. */
const phaseTitle = (steps, live) => {
	const edited = [...new Set(steps.filter((x) => ["Edit", "Edited", "Create"].includes(x.verb)).map((x) => x.file))];
	const explored = steps.some((x) => ["Read", "Find", "Fetch"].includes(x.verb));
	const ran = steps.filter((x) => !x.verb).length;
	const parts = [];
	if (edited.length === 1) parts.push(`${live ? "Editing" : "Edited"} ${edited[0].split("/").pop()}`);
	else if (edited.length) parts.push(`${live ? "Editing" : "Edited"} ${edited.length} files`);
	if (explored) parts.push(live ? "Exploring the project" : "Explored the project");
	if (ran === 1) parts.push(live ? "Executing a command" : "Ran a command");
	else if (ran) parts.push(`${live ? "Executing" : "Ran"} ${ran} commands`);
	return parts.join(" · ") || "Working";
};

const live = (x) => x.state === "working";
const word = (x) => WORDS[x.state ?? "idle"];
const filtered = (s) => s.sessions.filter((x) => s.machine === ALL.name || x.machine === s.machine);

const projectsOf = (sessions, sel) => {
	const groups = new Map();
	for (const x of sessions) {
		const key = `${x.machine}/${x.project}`;
		if (!groups.has(key)) groups.set(key, { name: x.project, rows: [] });
		groups.get(key).rows.push({ id: x.id, title: x.title, kind: x.kind, state: x.state, added: x.added, removed: x.removed, selected: x.id === sel });
	}
	return [...groups.values()];
};

/** What the palette lists for its query, in order, and the groups that draw it. Only sessions: the hero can open those, not the app's actions. */
export const paletteModel = (s) => {
	const q = (s.palette?.q ?? "").toLowerCase();
	const hit = (title) => title.toLowerCase().includes(q);
	const sessions = s.sessions.filter((x) => hit(x.title));
	const entries = [
		...sessions.filter((x) => x.state === "needs").map((x) => ({ group: "Up next", id: x.id, x })),
		...sessions.filter((x) => x.state !== "needs").slice(0, 4).map((x) => ({ group: "Sessions", id: x.id, x })),
	];
	const groups = [];
	entries.forEach((e, i) => {
		const row = { lead: e.x.state === "needs" ? { waiting: true } : { icon: "session" }, title: e.x.title, detail: `${e.x.project} · ${e.x.branch ?? "main"} · ${BRANDS[e.x.provider].name} · ${word(e.x)}` };
		row.selected = i === (s.palette?.i ?? 0);
		if (groups.at(-1)?.label !== e.group) groups.push({ label: e.group, rows: [] });
		groups.at(-1).rows.push(row);
	});
	return { entries, groups };
};

/** Replaces `from` in `html`, and throws if the kit's markup no longer has it, so a kit change can't silently break the hero. */
const swap = (html, from, to) => {
	if (typeof from === "string" ? !html.includes(from) : !from.test(html)) throw new Error(`hero: kit markup changed, no match for ${from}`);
	return html.replace(from, to);
};

/** What hero.js answers clicks on, made focusable and announced as buttons. */
const BUTTONS = ['<span class="z-machine-pill', '<div class="z-search"', '<span class="z-pbtn', '<span class="z-ibtn'];
const operable = (html) => BUTTONS.reduce((h, open) => h.replaceAll(open, `${open.slice(0, open.indexOf(" "))} tabindex="0" role="button"${open.slice(open.indexOf(" "))}`), html);

/** The composer's text is a real field; its draft lives in hero.js. */
const composerField = (html, state) =>
	swap(html, /<div class="z-input">[\s\S]*?<\/div><div class="z-bar">/, `<div class="z-input"><textarea class="h-field" rows="2" placeholder="${PLACEHOLDER[state]}" aria-label="Message the agent in this demo" autocomplete="off" spellcheck="false"></textarea></div><div class="z-bar">`);

/** The palette's query is a real field that owns the arrows, Enter and Escape; its rows are options. */
const paletteField = (html, i) => {
	let n = 0;
	return swap(
		swap(html, /<span class="z-grow">[\s\S]*?<\/span><\/span><span class="z-pesc">/, `<input class="h-pq z-grow" type="text" role="combobox" aria-expanded="true" aria-controls="h-presults" aria-autocomplete="list" aria-activedescendant="h-pr-${i}" aria-label="Search sessions" placeholder="Search sessions…" autocomplete="off" spellcheck="false"><span class="z-pesc">`),
		'<div class="z-presults">',
		'<div class="z-presults" id="h-presults" role="listbox" aria-label="Sessions">',
	).replaceAll('<div class="z-prow', () => `<div id="h-pr-${n}" role="option" aria-selected="${n++ === i}" class="z-prow`);
};

/** The machine menu: the machines are buttons; Manage machines… isn't something the hero can do. */
const menuHtml = (s) => {
	let n = 0;
	return machineMenu({ machines: MACHINES, current: s.machine === ALL.name ? null : s.machine }).replaceAll('<div class="z-menu-row', () =>
		n++ <= MACHINES.length ? '<div tabindex="0" role="button" class="z-menu-row' : '<div aria-disabled="true" class="z-menu-row h-inert',
	);
};

/** send_button.rs: the arrow sends what Enter sends, and steers a working turn once there's text; a working agent's empty box shows Stop, which the hero doesn't do. */
const sendButton = (state, typed) =>
	state === "working" && !typed
		? '<span class="z-send z-ready"><i class="z-stop"></i></span>'
		: `<span tabindex="0" role="button" aria-label="${state === "working" ? "Send now" : "Send"}"${typed ? "" : ' aria-disabled="true"'} class="z-send${typed ? " z-ready" : ""}">${icon("arrow-up", 16)}</span>`;

const windowHtml = (s, size, interactive) => {
	const sel = find(s, s.sel);
	const one = size[0] < 600;
	const list = one && s.pane === "list";
	const machine = s.machine === ALL.name ? ALL : MACHINES.find((m) => m.name === s.machine);
	const shown = filtered(s);
	const projects = projectsOf(shown, s.sel);
	const ids = projects.flatMap((p) => p.rows.map((r) => r.id));
	let n = 0;
	const side =
		one && !list
			? ""
			: sidebar({ width: one ? size[0] - 48 : 272, machine, inbox: s.sessions.filter((x) => x.state === "needs").length, projects, empty: !shown.length }).replaceAll(
					'<div class="z-row z-wt',
					() => `<div data-sid="${ids[n++]}"${interactive ? ' tabindex="0" role="button"' : ""} class="z-row z-wt`,
				);

	const items = [
		...sel.items.map((i) => (i.kind === "phase" ? { ...i, title: phaseTitle(i.steps, i.live) } : i)),
		...(live(sel) ? [{ kind: "working", id: "w", model: MODEL[sel.provider], secs: worked(sel, s.t) }] : []),
		...(sel.state === "needs" ? [{ kind: "permission", id: "p", who: BRANDS[sel.provider].short, ...sel.ask }] : []),
	];
	let k = 0;
	const chat = transcript(items).replaceAll('<div class="z-turn-row"', () => `<div data-k="${sel.id}-${items[k++].id}" class="z-turn-row"`);
	const state = live(sel) ? "working" : "idle";
	const box = composer({ text: interactive ? "" : s.draft, state, provider: sel.provider, model: MODEL[sel.provider], effort: "High" });
	const ready = interactive ? swap(box, /<span class="z-send[\s\S]*$/, `${sendButton(state, !!s.draft.trim())}</div></div>`) : box;
	const strip = tabStrip({ tabs: [{ title: sel.title, state: sel.state, selected: true }, { panel: "changes" }, { panel: "terminal" }] });
	const back = `<span class="z-strip-btn h-back"${interactive ? ' tabindex="0" role="button" aria-label="Show the sessions"' : ""}>${icon("sidebar-expand", 14)}</span>`;
	const main = list
		? ""
		: (one ? swap(strip, '<div class="z-strip">', `<div class="z-strip">${back}`) : strip) +
			`<div class="h-chat">${chat}</div><div class="h-dock"><div class="h-dock-in">${interactive ? composerField(ready, state) : box}${composerFooter({
				branch: sel.branch ?? "main",
				hint: live(sel) ? "Working · esc to stop" : "",
			})}</div></div>`;

	const overlays =
		(s.menu ? `<div class="h-menu">${interactive ? menuHtml(s) : machineMenu({ machines: MACHINES, current: s.machine === ALL.name ? null : s.machine })}</div>` : "") +
		(s.palette
			? `<div class="h-palette"${interactive ? ' role="dialog" aria-modal="true" aria-label="Search sessions"' : ""}>${(interactive ? (h) => paletteField(h, s.palette.i) : (h) => h)(
					palette({ query: interactive ? "" : s.palette.q, groups: paletteModel(s).groups }),
				)}</div>`
			: "");

	const html = appWindow({
		width: size[0],
		height: size[1],
		rail: one && !list ? false : null,
		className: one ? (list ? "h-one h-list" : "h-one") : "",
		label: "The Zoes window: sessions from Claude Code and Codex in the sidebar, one agent's turn in the chat",
		sidebar: side,
		main,
	});
	const body = interactive ? operable(swap(swap(html, 'role="img"', 'role="group"'), "aria-label=", 'aria-roledescription="live demo" aria-label=')) : html;
	return overlays ? `${body.slice(0, -"</div>".length)}${overlays}</div>` : body;
};

/** The phone is awake while a push shows or a session waits in Up next. */
export const awake = (s) => s.awake || s.sessions.some((x) => x.machine === MAC && x.state === "needs");

const phoneHtml = (s, interactive) => {
	const mine = s.sessions.filter((x) => x.machine === MAC);
	const row = (x) => ({
		id: x.id, title: x.title, provider: x.provider, status: x.state, meta: [x.project, x.branch ?? "main"],
		ask: x.state === "needs" ? x.ask.target : undefined, ago: x.ago ?? "now",
	});
	const upNext = ["needs", "failed", "done"].flatMap((state) => mine.filter((x) => x.state === state));
	const screen = phoneSessions({
		mac: "MacBook Pro",
		projects: [...new Set(mine.map((x) => x.project))],
		upNext: upNext.slice(0, 2).map(row),
	});
	const b = s.banner && !(s.t > s.banner.until + 0.6) && find(s, s.banner.id);
	const reply = b && b.items.findLast((i) => i.kind === "text");
	const banner = b
		? pushBanner({
				title: b.title,
				place: b.kind === "worktree" && b.branch ? `${b.project} · ${b.branch}` : b.project,
				line: s.banner.kind === "needs" ? askLine(b.ask.ask, b.ask.target) : reply.md.split("\n\n")[0],
				leaving: s.banner.leaving || s.t > s.banner.until,
			})
		: "";
	const html = phone({ screen: screen + banner, interactive, label: "Zoes on iPhone: the Mac's sessions, with the ones that need you first" });
	return interactive ? operable(html) : html;
};

/** Both frames for `s`; `interactive` adds what the browser's handlers need. */
export const render = (s, { size = SIZES.wide, interactive = false } = {}) => ({ window: windowHtml(s, size, interactive), phone: phoneHtml(s, interactive) });
