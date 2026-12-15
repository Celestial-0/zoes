// Plays the hero's scene (scene.js) in the browser and lets the visitor drive it: sessions, machines, ⌘K, the composer and the asks.
import { render, stateAt, find, answer, done, send, explore, open, awake, paletteModel, BEATS, SIZES, PHOTO, DEMO_REPLY } from "./scene.js";

const hero = document.getElementById("top");
/* Below this width hero.css shows the one-pane window, as hero.js draws it. */
const one = matchMedia("(max-width: 899px)");
/* Hero.astro draws both frames so the first paint fits; keep the one on screen and drop the other. */
for (const f of hero.querySelectorAll(".hero-window > [data-frame]")) {
	if ((f.dataset.frame === "one") === one.matches) f.removeAttribute("data-frame");
	else f.remove();
}
const winBox = hero.querySelector(".hero-window .z-fit");
const touch = matchMedia("(any-pointer: coarse)");
const onePane = () => one.matches || (touch.matches && winBox.clientWidth < 680);
const phoneBox = hero.querySelector(".hero-phone .z-fit");
const phoneWrap = hero.querySelector(".hero-phone");
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const field = () => winBox.querySelector(".h-field");

const REPLIES = {
	stale: ["Found it: the terminal was revealed before the restored buffer was written. It now waits for the write, and the tests pass.", 2, 12, 9],
	keyboard: ["The composer now follows the keyboard's frame on iPad, and the tests pass.", 1, 9, 4],
};

let s = stateAt(PHOTO);
let touched = false;
const queue = [];
const at = (t, beat, id) => {
	queue.push([t, beat, id]);
	queue.sort((a, b) => a[0] - b[0]);
};

/** Answers `id`'s ask and lets its turn run on to the end. */
const respond = (id, allow) => {
	if (find(s, id).state !== "needs") return;
	answer(id, allow)(s);
	const [reply, files, added, removed] = REPLIES[id] ?? ["I left the command alone. Check the change before you merge it.", 1, 4, 1];
	at(s.t + 0.6, (st) => st.banner?.leaving && (st.banner = null));
	at(s.t + 7, done(id, allow ? reply : "I didn't run it, so the change is untested. Run the tests before you merge it.", files, added, removed, "10:09"), id);
};

/** Plays the story from `from` (the first time, from the frame Hero.astro drew), and again from the start every LOOP seconds until the visitor takes over. */
const LOOP = 30;
const play = (from = 0) => {
	s = stateAt(from, BEATS);
	queue.length = 0;
	for (const beat of BEATS) if (beat[0] > from) at(...beat);
	at(10.4, () => touched || respond("stale", true));
	at(17.4, (st) => touched || open(st, "stale"));
	at(LOOP, () => touched || play());
};
if (!still) play(PHOTO);

/* Patching the live DOM instead of replacing it keeps spinners and sweeps running through every update. */
const same = (a, b) =>
	a.nodeType === b.nodeType &&
	(a.nodeType !== 1 || (a.tagName === b.tagName && a.getAttribute("class") === b.getAttribute("class") && a.dataset.k === b.dataset.k && a.dataset.sid === b.dataset.sid));

const morphChildren = (from, to) => {
	let cur = from.firstChild;
	for (const b of [...to.childNodes]) {
		const k = b.nodeType === 1 ? b.dataset.k : undefined;
		let a = cur;
		if (k) {
			a = [...from.children].find((c) => c.dataset.k === k) ?? null;
			if (a && a !== cur) from.insertBefore(a, cur);
		}
		if (a && same(a, b)) {
			if (a.nodeType === 1) morph(a, b);
			else if (a.data !== b.data) a.data = b.data;
			cur = a.nextSibling;
		} else {
			from.insertBefore(b, cur);
			a?.remove();
			cur = b.nextSibling;
		}
	}
	while (cur) {
		const next = cur.nextSibling;
		cur.remove();
		cur = next;
	}
};

const morph = (a, b) => {
	for (const { name, value } of [...b.attributes]) if (a.getAttribute(name) !== value) a.setAttribute(name, value);
	for (const { name } of [...a.attributes]) if (!b.hasAttribute(name)) a.removeAttribute(name);
	morphChildren(a, b);
};

const patch = (box, html) => {
	const t = document.createElement("template");
	t.innerHTML = html;
	morphChildren(box, t.content);
};

/* The window's size in app points: about 0.8 of a point per pixel, so its rows and buttons stay at least 24px; one pane when narrow. */
const sizeFor = () => {
	if (onePane()) return SIZES.one;
	const w = Math.round(Math.min(SIZES.wide[0], Math.max(720, winBox.clientWidth / 0.8)));
	return [w, Math.max(536, Math.round(w * 0.625))];
};

let size = SIZES.wide;
/** What to focus once the next draw lands: a selector in the window, since a draw may replace the element, or an element outside it. */
let focusNext = null;
const draw = () => {
	size = sizeFor();
	if (!onePane()) s.pane = "chat";
	winBox.style.setProperty("--fw", size[0]);
	winBox.style.setProperty("--fh", size[1]);
	winBox.style.setProperty("--k", winBox.clientWidth / size[0]);
	const r = render(s, { size, interactive: true });
	patch(winBox, r.window);
	patch(phoneBox, r.phone);
	phoneWrap.toggleAttribute("data-awake", awake(s));
	const f = field();
	if (f && f !== document.activeElement && f.value !== s.draft) f.value = s.draft;
	const next = typeof focusNext === "string" ? winBox.querySelector(focusNext) : focusNext?.isConnected ? focusNext : null;
	next?.focus({ preventScroll: true });
	if (next?.matches(".h-pq")) next.closest(".h-palette").scrollIntoView({ block: "nearest" });
	focusNext = null;
};
new ResizeObserver(() => {
	const [w, h] = sizeFor();
	if (w !== size[0] || h !== size[1]) draw();
}).observe(winBox.parentElement);

/* The clock: virtual seconds that only pass while the hero is on screen and the tab is visible. */
let visible = false;
let timer = 0;
let last = 0;
const STEP = 200;
const tick = () => {
	const now = performance.now();
	const prev = s.t;
	s.t += Math.min(now - last, 4 * STEP) / 1000;
	last = now;
	let changed = Math.floor(prev) !== Math.floor(s.t);
	while (queue.length && queue[0][0] <= s.t) {
		queue.shift()[1](s);
		changed = true;
	}
	if (changed) draw();
};
const run = () => {
	const on = visible && !document.hidden;
	hero.toggleAttribute("data-paused", !on);
	clearInterval(timer);
	if (!on) return;
	last = performance.now();
	timer = setInterval(tick, STEP);
};
new IntersectionObserver(([e]) => {
	visible = e.isIntersecting;
	if (!visible && (s.palette || s.menu)) {
		s.palette = null;
		s.menu = false;
		draw();
	}
	run();
}).observe(hero);
document.addEventListener("visibilitychange", run);

const update = (f) => {
	touched = true;
	f();
	draw();
};

const select = (id) => {
	const x = find(s, id);
	open(s, id);
	if (s.machine !== "All machines" && s.machine !== x.machine) s.machine = x.machine;
};

/* The palette remembers what had focus, by a selector since draws replace nodes, and gives it back when it closes. */
let opener = null;
const focusKey = (el) =>
	el === document.body || !el ? null
	: !winBox.contains(el) ? el
	: el.matches(".h-field, .z-search, .z-machine-pill") ? `.${el.classList[0]}`
	: el.dataset.sid ? `.z-row[data-sid="${el.dataset.sid}"]`
	: el;

const openPalette = () => {
	opener = focusKey(document.activeElement);
	s.menu = false;
	s.palette = { q: "", i: 0 };
	focusNext = ".h-pq";
};

const closePalette = () => {
	s.palette = null;
	focusNext = opener;
};

const pick = (i) => {
	const e = paletteModel(s).entries[i];
	closePalette();
	if (e) select(e.id);
};

const focusComposer = () => (focusNext = ".h-field");

/** Enter and the send arrow both land here. */
const submit = () => {
	const text = (field()?.value ?? s.draft).trim();
	if (!text) return;
	const id = s.sel;
	for (let i = queue.length - 1; i >= 0; i--) if (queue[i][2] === id) queue.splice(i, 1);
	update(() => {
		send(id, text)(s);
		s.draft = "";
		const f = field();
		if (f) f.value = "";
	});
	at(s.t + 1.2, explore(id), id);
	at(s.t + 4.5, done(id, DEMO_REPLY, 0, 0, 0, "10:08"), id);
};

winBox.addEventListener("click", (ev) => {
	const el = ev.target;
	if (el.closest(".h-pq, .h-inert")) return;
	const row = el.closest(".z-row[data-sid]");
	const menuRow = el.closest(".h-menu .z-menu-row");
	const prow = el.closest(".h-palette .z-prow");
	update(() => {
		if (el.closest(".h-field")) {
			s.menu = false;
			s.palette = null;
		} else if (menuRow) {
			const i = [...winBox.querySelectorAll(".h-menu .z-menu-row")].indexOf(menuRow);
			s.machine = ["All machines", "This Mac", "devbox", "studio-mini"][i];
			s.menu = false;
		} else if (el.closest(".z-machine-pill")) {
			s.menu = !s.menu;
			s.palette = null;
		} else if (prow) {
			pick([...winBox.querySelectorAll(".h-palette .z-prow")].indexOf(prow));
		} else if (el.closest(".h-palette")) {
			focusNext = ".h-pq";
		} else if (el.closest(".z-search")) {
			openPalette();
		} else if (row) {
			s.menu = false;
			s.palette = null;
			select(row.dataset.sid);
		} else if (el.closest(".h-back")) {
			s.pane = "list";
		} else if (el.closest(".z-allow")) {
			respond(s.sel, true);
		} else if (el.closest(".z-deny")) {
			respond(s.sel, false);
		} else if (el.closest(".z-send[role=button]")) {
			submit();
			focusComposer();
		} else if (el.closest(".z-composer, .z-pbtn")) {
			s.menu = false;
			s.palette = null;
			focusComposer();
		} else {
			s.menu = false;
			s.palette = null;
		}
	});
});

/* Focusing the composer is taking over: the story stops switching sessions under it. */
winBox.addEventListener("focusin", (ev) => ev.target.matches(".h-field") && (touched = true));

winBox.addEventListener("input", (ev) => {
	if (ev.target.matches(".h-field")) update(() => (s.draft = ev.target.value));
	else if (ev.target.matches(".h-pq") && s.palette) update(() => ((s.palette.q = ev.target.value), (s.palette.i = 0)));
});

winBox.addEventListener("keydown", (ev) => {
	const t = ev.target;
	if (t.matches(".h-pq") && s.palette) {
		const p = s.palette;
		const last = paletteModel(s).entries.length - 1;
		const keys = {
			ArrowDown: () => (p.i = Math.max(0, Math.min(p.i + 1, last))),
			ArrowUp: () => (p.i = Math.max(p.i - 1, 0)),
			Enter: () => pick(p.i),
			Escape: closePalette,
			Tab: () => (focusNext = ".h-pq"),
		};
		if (!keys[ev.key] || ev.isComposing) return;
		ev.preventDefault();
		ev.stopPropagation();
		update(keys[ev.key]);
		if (ev.key.startsWith("Arrow")) winBox.querySelector(".z-prow.z-on")?.scrollIntoView({ block: "nearest" });
	} else if (t.matches(".h-field")) {
		if (ev.key === "Escape") t.blur();
		if (ev.key !== "Enter" || ev.shiftKey || ev.isComposing) return;
		ev.preventDefault();
		submit();
	}
});

/* Enter or Space presses a focused button; focus stays on what it was, or moves to what the press opened. */
const press = (box) => (ev) => {
	const btn = ev.target.closest?.('[role="button"]');
	if (!btn || (ev.key !== "Enter" && ev.key !== " ")) return;
	ev.preventDefault();
	ev.stopPropagation();
	const sid = btn.dataset.sid;
	const back = btn.matches(".h-back");
	btn.click();
	const next = sid ? (onePane() ? ".h-back" : `.z-row[data-sid="${sid}"]`) : back ? ".z-row.z-on" : null;
	if (next) box.querySelector(next)?.focus({ preventScroll: true });
};
winBox.addEventListener("keydown", press(winBox));
phoneBox.addEventListener("keydown", press(phoneBox));

phoneBox.addEventListener("click", (ev) => {
	const btn = ev.target.closest(".z-ibtn");
	const ask = btn?.closest(".z-iask[data-sid]");
	if (ask) update(() => respond(ask.dataset.sid, btn.classList.contains("z-iprimary")));
});

document.addEventListener("keydown", (ev) => {
	if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "k" && visible) {
		ev.preventDefault();
		update(() => (s.palette ? closePalette() : openPalette()));
	} else if (ev.key === "Escape" && (s.palette || s.menu)) {
		update(() => (s.palette ? closePalette() : (s.menu = false)));
	}
});

draw();
hero.classList.add("h-live");
