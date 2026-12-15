// Not from the app: scales the kit's fixed-size frames (appWindow at 1440×900pt, phone at 393×852pt) to the page, as desktop/demo did.

/**
 * Wraps a fixed-size frame so it lays out at `scale` without scripts, and at its container's width once `fit()` runs.
 * @example framed(appWindow({...}), { width: 1440, height: 900, scale: 0.75 })
 */
export const framed = (html, { width = 1440, height = 900, scale = 0.75 } = {}) =>
	`<div class="z-fit" style="--fw:${width};--fh:${height};--k:${scale}">${html}</div>`;

/** Browser only: scales frames to their containers and pauses offscreen frames and standalone indicators. */
export const fit = (root = document) => {
	const boxes = root.querySelectorAll(".z-fit:not(.z-fluid)");
	const ro = new ResizeObserver((entries) => {
		for (const e of entries) e.target.style.setProperty("--k", e.contentRect.width / Number(getComputedStyle(e.target).getPropertyValue("--fw")));
	});
	for (const box of boxes) {
		box.classList.add("z-fluid");
		ro.observe(box);
	}
	const visibility = new IntersectionObserver((entries) => {
		for (const { target, isIntersecting } of entries) target.classList.toggle("z-offscreen", !isIntersecting);
	});
	for (const item of root.querySelectorAll(".z-fit, .z-gspin, .z-spin, .z-sweep, .z-ishimmer, .z-caret, .z-cursor, .z-push")) {
		visibility.observe(item);
	}
	return ro;
};
