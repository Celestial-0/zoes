// Shared by the landing demos. Not from the app: the canvas frame, a small render loop, and pacing that waits while a demo is offscreen.
import { appWindow } from "../ui/kit.js";

export const reduced = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Waits `ms` (0 with reduced motion), then keeps waiting while the demo is offscreen, so nothing runs where nobody looks. */
export const wait = async (root, ms) => {
	await sleep(reduced() ? 0 : ms);
	if (root.dataset.live === "off") await new Promise((resolve) => root.addEventListener("demo-visible", resolve, { once: true }));
};

/** A fixed-size canvas of `w`×`h` points holding app UI; `fit()` scales its frame. */
export const canvas = (w, h, html, extra = "") => `<div class="z-ui l-canvas ${extra}" style="width:${w}px;height:${h}px">${html}</div>`;

/** An app window at `w`×`h`: the rail, a sidebar and a main card. */
export const desk = ({ w, h, side = "", main = "", label = "Zoes" }) => appWindow({ width: w, height: h, rail: null, sidebar: side, main, label });

/** A named region a demo redraws on its own; `display: contents` keeps it out of the layout (landing.css). */
export const p = (name, html = "", extra = "") => `<div data-part="${name}"${extra ? ` class="${extra}"` : ""}>${html}</div>`;

/** Main-card body: `fill` takes what the tab strip leaves, `dock` holds the composer under it. */
export const fill = (html, bottom = false) => `<div class="l-fill${bottom ? " l-bottom" : ""}">${html}</div>`;
export const dock = (html) => `<div class="l-dock"><div>${html}</div></div>`;

/**
 * Wires a demo. `view(state)` returns `{ part: html }` for the root's `[data-part]` elements (made with `p()`, nested or not); a part is redrawn only when its html changes,
 * so spinners elsewhere keep their phase. `on` maps a selector to `fn(index, el, event)` or `[fn, label]`; matched elements become
 * keyboard buttons after every draw. List an inner selector before the one that contains it: the first match wins.
 */
export const stage = (root, { state, view, on = {} }) => {
	const parts = Object.fromEntries([...root.querySelectorAll("[data-part]")].map((el) => [el.dataset.part, el]));
	const last = {};
	const rules = Object.entries(on).map(([sel, v]) => [sel, ...(Array.isArray(v) ? v : [v])]);
	const live = root.querySelector("[data-say]");
	let trigger;
	const draw = () => {
		const active = document.activeElement;
		const key = root.contains(active) && active.dataset.focus;
		const before = root.querySelector('[role="dialog"]');
		for (const [name, html] of Object.entries(view(state))) {
			const el = parts[name];
			if (!el || last[name] === html) continue;
			last[name] = html;
			el.innerHTML = html;
		}
		for (const frame of root.querySelectorAll(".z-window, .z-phone, .l-canvas")) {
			frame.setAttribute("role", "group");
			if (!frame.hasAttribute("aria-label")) frame.setAttribute("aria-labelledby", root.closest("article").getAttribute("aria-labelledby"));
		}
		for (const [sel, , label] of rules) {
			root.querySelectorAll(sel).forEach((el, i) => {
				const name = typeof label === "function" ? label(i, el) : label;
				el.dataset.focus = sel + (name || el.title || (el.matches("button") ? "" : el.textContent));
				if (el.matches("button, a")) return;
				el.tabIndex = 0;
				if (!el.hasAttribute("role")) el.setAttribute("role", "button");
				if (name) el.setAttribute("aria-label", name);
			});
		}
		const dialog = root.querySelector('[role="dialog"]');
		if (dialog && !before) {
			trigger = root.querySelector(".z-hostchip")?.dataset.focus || key;
			dialog.querySelector(".z-button").focus();
		} else if ((before && !dialog) || (key && !active.isConnected)) {
			const id = before ? trigger : key;
			const target = root.querySelector(`[data-focus="${CSS.escape(id)}"]:not(:disabled)`);
			const fallback = root.querySelector(".l-reset, [aria-pressed=true]") || root.querySelector("[data-focus]:not(:disabled)");
			(target || fallback || root).focus({ preventScroll: true });
		}
	};
	root.addEventListener("click", (e) => {
		for (const [sel, fn] of rules) {
			const el = e.target.closest(sel);
			if (!el || !root.contains(el)) continue;
			const i = [...root.querySelectorAll(sel)].indexOf(el);
			if (document.activeElement !== el) el.focus({ preventScroll: true });
			fn(i, el, e);
			draw();
			return;
		}
	});
	root.addEventListener("keydown", (e) => {
		const dialog = root.querySelector('[role="dialog"]');
		if (dialog && (e.key === "Escape" || e.key === "Tab")) {
			e.preventDefault();
			const buttons = [...dialog.querySelectorAll('[role="button"], button')];
			if (e.key === "Escape") dialog.querySelector(".z-button").click();
			else buttons[(buttons.indexOf(e.target) + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length].focus();
			return;
		}
		if ((e.key === "Enter" || e.key === " ") && e.target.matches('[role="button"], [role="switch"]') && !e.target.matches("button, a")) {
			e.preventDefault();
			e.target.click();
		}
	});
	draw();
	return { draw, state, say: (t) => live && (live.textContent = t) };
};

/** Types `text` into `set(partial)` a character at a time (all at once with reduced motion). */
export const typeInto = async (root, text, set, { gap = 34, signal } = {}) => {
	if (reduced()) return set(text);
	for (let i = 1; i <= text.length && !signal?.aborted; i++) {
		set(text.slice(0, i));
		await wait(root, gap);
	}
};
