// Landing loader: scales the frames, mounts each demo when it first comes into view, pauses it offscreen and marks the visitor's OS.
import { fit } from "../ui/fit.js";

const frames = [...document.querySelectorAll(".l-demo .z-fit")];
fit({ querySelectorAll: () => frames.filter((f) => !f.closest("[data-scroll]")) });

const demos = document.querySelectorAll("[data-demo]");
const mounted = new WeakSet();
const watch = new IntersectionObserver(
	(entries) => {
		for (const { target, isIntersecting } of entries) {
			target.dataset.live = isIntersecting ? "on" : "off";
			if (isIntersecting) target.dispatchEvent(new Event("demo-visible"));
			if (isIntersecting && !mounted.has(target)) {
				mounted.add(target);
				import(`./${target.dataset.demo}.js`).then((m) => m.mount(target)).catch((e) => console.error(`landing demo ${target.dataset.demo}`, e));
			}
		}
	},
	{ rootMargin: "120px 0px" },
);
for (const d of demos) {
	d.dataset.live = "off";
	watch.observe(d);
}

const os = /Mac/i.test(navigator.platform) ? "mac" : /Win/i.test(navigator.platform) ? "windows" : /Linux|X11/i.test(navigator.platform) ? "linux" : "";
document.querySelector(`.l-os[data-os="${os}"]`)?.setAttribute("data-yours", "");

for (const b of document.querySelectorAll("[data-copy]")) {
	b.addEventListener("click", async () => {
		try {
			await navigator.clipboard.writeText(b.dataset.copy);
			b.textContent = "Copied";
		} catch {
			b.textContent = "Select and copy";
		}
		setTimeout(() => (b.textContent = "Copy"), 1800);
	});
}
