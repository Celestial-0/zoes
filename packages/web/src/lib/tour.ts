const tour = document.querySelector<HTMLElement>(".tour")!;
const get = (selector: string) => tour.querySelector<HTMLElement>(selector)!;
const screen = get(".z-window");
const log = get(".log");
const promptText = get(".start .z-input").firstChild!;
const prompt = promptText.textContent!;
const send = get(".start .z-send");
const pointer = get(".pointer");
const play = get(".play");
const activeSession = get(".z-wt.z-on");
const [profiles, animation] = tour.querySelectorAll<HTMLElement>(".z-wt:not(.z-on):has(.z-gspin)");
const inbox = get(".z-inbox .z-count");
const duration = 26;
const tabs = [...tour.querySelectorAll<HTMLButtonElement>(".split .z-tab")];
const panelTimes = [9.3, 13, 17] as const;
const diffTime = 10.5;
const scenes = [...tour.querySelectorAll<HTMLElement>("[data-at], [data-until]")].map(element => ({
	element,
	from: Number(element.dataset.at ?? 0),
	to: Number(element.dataset.until ?? Infinity),
}));

// Start moving before the click so the pointer arrives just ahead of the result.
const clicks: [number, string][] = [
	[4.1, ".start .z-send"],
	[8, ".conversation .z-strip-btn:nth-last-child(2)"],
	[panelTimes[0], "[data-tool=changes]"],
	[diffTime, ".z-file.z-on"],
	[panelTimes[1], ".split .z-tab:nth-child(2)"],
	[panelTimes[2], ".split .z-tab:nth-child(3)"],
	[19, "figure .save"],
	[20.8, ".saved"],
];

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let paused = reduced.matches;
let time = paused ? 22 : 0;
let visible = false;
let frame = 0;
let previous = 0;
let target = "";

function pointAt(selector: string) {
	const rect = get(selector).getBoundingClientRect();
	const bounds = screen.getBoundingClientRect();
	const scale = screen.offsetWidth / bounds.width;
	const x = (rect.left + rect.width / 2 - bounds.left) * scale;
	const y = (rect.top + rect.height / 2 - bounds.top) * scale;
	pointer.style.transform = `translate(${x}px, ${y}px)`;
}

function render() {
	const t = time;
	let changed = false;
	for (const { element, from, to } of scenes) {
		const hidden = t < from || t >= to;
		if (element.hidden !== hidden) {
			element.hidden = hidden;
			changed = true;
		}
	}
	if (changed) log.scrollTop = log.scrollHeight;

	if (t < 4.1) {
		const length = Math.floor(prompt.length * Math.min(1, Math.max(0, (t - .45) / 2.85)));
		if (promptText.textContent?.length !== length) promptText.textContent = prompt.slice(0, length);
		send.classList.toggle("z-ready", length > 0);
	}
	tour.classList.toggle("sent", t >= 4.1);
	tour.classList.toggle("edited", t >= 6.7);
	if (changed) {
		profiles!.classList.toggle("z-done", t >= 7.2);
		animation!.classList.toggle("waiting", t >= 13);
		inbox.textContent = t >= 13 ? "2" : "1";
		activeSession.classList.toggle("z-done", t >= 21.6);
	}
	tour.classList.toggle("restarting", !paused && t >= duration - .25);
	const tab = t >= panelTimes[2] ? 2 : t >= panelTimes[1] ? 1 : 0;
	if (changed) tabs.forEach((el, i) => {
		el.classList.toggle("z-on", tab === i);
		el.setAttribute("aria-pressed", String(tab === i));
	});

	const cue = clicks.find(([at]) => t >= at - 1 && t < at);
	const selector = cue?.[1] ?? "";
	if (selector !== target) {
		target = selector;
		if (target) pointAt(target);
	}
	pointer.classList.toggle("active", !!cue);
	pointer.classList.toggle("pressed", !!cue && cue[0] - t < .15);
	pointer.classList.toggle("agent", t >= panelTimes[2]);
}

function tick(now: number) {
	if (now - previous >= 1000 / 30) {
		time = (time + (now - previous) / 1000) % duration;
		previous = now;
		render();
	}
	frame = requestAnimationFrame(tick);
}

function sync() {
	cancelAnimationFrame(frame);
	const running = visible && !paused && !document.hidden;
	tour.classList.toggle("paused", !running);
	play.setAttribute("aria-label", paused ? "Play demo" : "Pause demo");
	if (running) {
		previous = performance.now();
		frame = requestAnimationFrame(tick);
	}
}

play.onclick = () => {
	paused = !paused;
	if (!paused && reduced.matches && time === 22) time = 0;
	sync();
};
tabs.forEach((button, i) => {
	button.onfocus = () => {
		paused = true;
		sync();
	};
	button.onclick = () => {
		paused = true;
		time = i === 0 ? diffTime : panelTimes[i]!;
		sync();
		render();
	};
});

new ResizeObserver(() => {
	if (target) pointAt(target);
	log.scrollTop = log.scrollHeight;
}).observe(screen);
const threshold = .25;
new IntersectionObserver(([entry]) => {
	visible = entry.intersectionRatio >= threshold;
	sync();
}, { threshold }).observe(tour);
document.addEventListener("visibilitychange", sync);
reduced.onchange = () => { paused = reduced.matches; sync(); };

render();
sync();

export {};
