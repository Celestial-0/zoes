type Step = [number, () => void];
type Find = (selector: string) => HTMLElement;
const motion = matchMedia("(prefers-reduced-motion: no-preference)");
const out = "cubic-bezier(.23, 1, .32, 1)";
const move = "cubic-bezier(.77, 0, .175, 1)";

function enter(node: Element, delay = 0) {
	node.animate([{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }],
		{ duration: 250, easing: out, delay, fill: "backwards" });
}

function press(node: Element) {
	node.animate({ transform: ["none", "scale(.95)", "none"], opacity: [1, .55, 1] }, { duration: 200, easing: move });
}

function variant(original: Element, next: Element) {
	next.remove();
	return (show: boolean) => show ? original.replaceWith(next) : next.replaceWith(original);
}

function preview(selector: string, setup: (get: Find, next: Find) => Step[]) {
	const root = document.querySelector<HTMLElement>(selector);
	if (!root) return;
	const template = (root.nextElementSibling as HTMLTemplateElement).content;
	const steps = setup(s => root.querySelector<HTMLElement>(s)!, s => template.querySelector<HTMLElement>(s)!);
	const [, reset] = steps[0];
	let timer: number;
	let visible = false;

	function play(i: number) {
		const [duration, action] = steps[i];
		action();
		timer = window.setTimeout(() => play((i + 1) % steps.length), duration);
	}

	const sync = () => {
		clearTimeout(timer);
		const active = visible && motion.matches && !document.hidden;
		root.classList.toggle("z-offscreen", !active);
		if (active) play(0);
		else reset();
	};

	new IntersectionObserver(([entry]) => {
		visible = entry.intersectionRatio >= .4;
		sync();
	}, { threshold: .4 }).observe(root);
	motion.addEventListener("change", sync);
	document.addEventListener("visibilitychange", sync);
}

preview("#board .visual", (get, next) => {
	const board = variant(get(".z-board"), next(".z-board"));
	const cards = () => [...get(".z-cols").querySelectorAll<HTMLElement>(".z-ticket")];
	function start() {
		const key = (card: Element) => card.querySelector(".z-key")!.textContent;
		const positions = new Map(cards().map(card => [key(card), [card.offsetLeft, card.offsetTop]]));
		board(true);
		for (const card of cards()) {
			const [x, y] = positions.get(key(card))!;
			const dx = x - card.offsetLeft;
			const dy = y - card.offsetTop;
			if (dx || dy) card.animate({ transform: [`translate(${dx}px, ${dy}px)`, "none"] }, { duration: 550, easing: move });
		}
		enter(get('[data-col="working"] .z-diffstat'), 550);
		enter(get(".z-meter"), 400);
	}
	return [
		[1200, () => board(false)],
		[200, () => press(get(".z-quick"))],
		[3800, start],
		[550, () => { board(false); enter(get(".z-cols")); }],
	];
});

preview("#orchestrator .visual", (get, next) => {
	const panel = variant(get(".z-delegated"), next(".z-delegated"));
	const reply = variant(get(".z-md"), next(".z-md"));
	return [
		[3200, () => { panel(false); reply(false); }],
		[4200, () => {
			panel(true);
			reply(true);
			get(".z-delegated").querySelectorAll(".z-drow").forEach((row, i) => enter(row, i * 80));
			enter(get(".z-md"), 240);
		}],
	];
});

preview("#review .visual", (get, next) => {
	const message = get(".z-commit-field .z-grow");
	const placeholder = message.textContent;
	const commit = get(".z-split");
	const committed = variant(get(".z-files"), next(".committed"));
	const title = "Extract restore helpers";
	return [
		[600, () => {
			committed(false);
			message.textContent = placeholder;
			message.classList.remove("typing");
			message.classList.add("z-placeholder");
			commit.classList.remove("z-ready");
		}],
		[1100, () => get(".z-diff").querySelectorAll(".z-l-add").forEach((line, i) => {
			line.animate({ opacity: [.4, 1] }, { duration: 250, delay: 80 * i, easing: out, fill: "backwards" });
		})],
		[200, () => {
			press(get(".z-write"));
			message.textContent = "";
			message.classList.replace("z-placeholder", "typing");
		}],
		...Array.from(title, letter => [50, () => { message.textContent += letter; }] as Step),
		[650, () => {
			message.classList.remove("typing");
			commit.classList.add("z-ready");
		}],
		[200, () => press(commit)],
		[2300, () => {
			committed(true);
			message.textContent = placeholder;
			message.classList.add("z-placeholder");
			commit.classList.remove("z-ready");
			enter(get(".committed"));
		}],
	];
});

preview("#github-pr .visual", (get, next) => {
	const sent = variant(get(".actions"), next(".sent"));
	return [
		[2800, () => sent(false)],
		[200, () => press(get(".z-button"))],
		[3400, () => { sent(true); enter(get(".sent")); }],
	];
});

preview("#iphone .visual", (get, next) => {
	const updates = [".z-iscreen", ".z-itabs", ".z-ipermission"].map(s => variant(get(s), next(s)));
	function approve(approved: boolean) {
		const log = get(".z-ilog");
		const y = log.offsetTop;
		updates.forEach(update => update(approved));
		log.animate({ transform: [`translateY(${y - log.offsetTop}px)`, "none"] }, { duration: 250, easing: out });
		enter(get(".z-ipermission"));
		enter(get(".z-itab em"), 160);
	}
	return [
		[1600, () => updates.forEach(update => update(false))],
		[200, () => press(get(".z-iactions .z-iprimary > span"))],
		[3800, () => {
			approve(true);
			enter(get(".z-irow:has(.z-ishimmer)"), 80);
		}],
		[550, () => approve(false)],
	];
});

for (const [id, delay] of [["switch-agents", 2000], ["checkpoints", 3800]] as const) {
	preview(`#${id} .preview`, (get, next) => {
		const result = variant(get(".scene"), next(".scene"));
		return [
			[delay, () => result(false)],
			[200, () => press(get(".z-send, .z-button"))],
			[7200 - delay, () => {
				result(true);
				[...get(".scene").children].forEach((child, i) => enter(child, i * 80));
			}],
		];
	});
}

preview("#handoff", (get, next) => {
	const sub = get(".z-dsub2");
	const idle = sub.textContent;
	const moving = next(".z-movestatus");
	const done = next(".z-movestatus:last-child");
	const duration = 1750;
	get(".z-dest").style.setProperty("--run", duration + "ms");
	return [
		[1200, () => { sub.textContent = idle; }],
		[200, () => press(get(".z-radio"))],
		[duration, () => { sub.replaceChildren(moving); enter(moving); }],
		[3200, () => { sub.replaceChildren(done); enter(done); }],
	];
});

preview("#automation", (get, next) => {
	const duration = 3150;
	next(".z-lastrun").style.setProperty("--run", duration + "ms");
	const running = variant(get(".z-lastrun"), next(".z-lastrun"));
	return [
		[600, () => running(false)],
		[duration, () => { running(true); enter(get(".z-lastrun")); }],
		[3600, () => {
			running(false);
			enter(get(".z-lastrun"));
			enter(get(".z-strip-bars i:last-child"), 80);
		}],
	];
});
