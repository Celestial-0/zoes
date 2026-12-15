import { fit } from "/ui/fit.js";

fit();


const slug = (text) => text.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

function progress(article) {
	const bar = document.querySelector(".b-progress i");
	if (!bar || !article) return;
	let queued = false;
	const update = () => {
		queued = false;
		const rect = article.getBoundingClientRect();
		const span = rect.height - innerHeight * 0.5;
		const done = span > 0 ? Math.min(1, Math.max(0, (innerHeight * 0.25 - rect.top) / span)) : 0;
		bar.style.transform = `scaleX(${done})`;
	};
	const queue = () => {
		if (!queued) {
			queued = true;
			requestAnimationFrame(update);
		}
	};
	addEventListener("scroll", queue, { passive: true });
	addEventListener("resize", queue);
	update();
}

function toc(article) {
	const aside = document.querySelector("[data-toc]");
	const headings = article ? [...article.querySelectorAll("h2")] : [];
	if (!aside || headings.length < 2) return;
	const list = document.createElement("ol");
	const links = headings.map((h) => {
		if (!h.id) h.id = slug(h.textContent);
		const li = document.createElement("li");
		const a = document.createElement("a");
		a.href = `#${h.id}`;
		a.textContent = h.textContent;
		li.append(a);
		list.append(li);
		return a;
	});
	aside.append(list);
	aside.hidden = false;

	let queued = false;
	const update = () => {
		queued = false;
		const line = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) + 24;
		let at = 0;
		headings.forEach((h, i) => {
			if (h.getBoundingClientRect().top <= line) at = i;
		});
		if (innerHeight + scrollY >= document.documentElement.scrollHeight - 4) at = headings.length - 1;
		links.forEach((a, i) => {
			a.classList.toggle("read", i < at);
			if (i === at) a.setAttribute("aria-current", "location");
			else a.removeAttribute("aria-current");
		});
	};
	const queue = () => {
		if (!queued) {
			queued = true;
			requestAnimationFrame(update);
		}
	};
	addEventListener("scroll", queue, { passive: true });
	addEventListener("resize", queue);
	update();
}

function flash(button, label) {
	const text = button.querySelector("span");
	button.dataset.label ??= text.textContent;
	clearTimeout(button.timer);
	text.textContent = label;
	button.classList.add("done");
	button.timer = setTimeout(() => {
		text.textContent = button.dataset.label;
		button.classList.remove("done");
	}, 1800);
}

async function copy(text) {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		const area = document.createElement("textarea");
		area.value = text;
		area.style.position = "fixed";
		area.style.opacity = "0";
		document.body.append(area);
		area.select();
		const ok = document.execCommand("copy");
		area.remove();
		return ok;
	}
}

function share() {
	const url = document.querySelector('link[rel="canonical"]')?.href ?? location.href;
	const copyButton = document.querySelector("[data-copy-link]");
	const shareButton = document.querySelector("[data-share]");
	copyButton?.addEventListener("click", async () => flash(copyButton, (await copy(url)) ? "Copied" : "Copy failed"));
	if (shareButton && navigator.share) {
		shareButton.hidden = false;
		shareButton.addEventListener("click", () => navigator.share({ title: document.title, url }).catch(() => {}));
	}
}

function codeCopy(article) {
	if (!article) return;
	for (const pre of article.querySelectorAll("pre")) {
		const button = document.createElement("button");
		button.type = "button";
		button.className = "b-copy";
		button.setAttribute("aria-label", "Copy code");
		button.innerHTML = "<span>Copy</span>";
		button.addEventListener("click", async () => flash(button, (await copy(pre.querySelector("code")?.innerText ?? pre.innerText)) ? "Copied" : "Failed"));
		pre.append(button);
	}
}

function wideTables(article) {
	if (!article) return;
	for (const wrap of article.querySelectorAll(".table-wrap")) {
		wrap.tabIndex = 0;
		wrap.setAttribute("role", "region");
		wrap.setAttribute("aria-label", "Table, scrolls sideways");
	}
}

function filter() {
	const cards = [...document.querySelectorAll("[data-post]")];
	if (cards.length === 0) return;
	const input = document.querySelector("[data-q]");
	const chips = [...document.querySelectorAll("[data-filter]")];
	const empty = document.querySelector("[data-empty]");
	const count = document.querySelector("[data-count]");
	let cat = "all";
	const apply = () => {
		const q = input.value.trim().toLowerCase();
		let shown = 0;
		for (const card of cards) {
			const hit = (cat === "all" || card.dataset.cat === cat) && (!q || card.dataset.text.includes(q));
			card.hidden = !hit;
			if (hit) shown++;
		}
		empty.hidden = shown > 0;
		count.textContent = `${shown} earlier ${shown === 1 ? "post" : "posts"}`;
	};
	for (const chip of chips) {
		chip.addEventListener("click", () => {
			cat = chip.dataset.filter;
			for (const c of chips) c.setAttribute("aria-pressed", String(c === chip));
			apply();
		});
	}
	input.addEventListener("input", apply);
	document.querySelector("[data-reset]")?.addEventListener("click", () => {
		input.value = "";
		chips[0].click();
	});
	apply();
}

const article = document.querySelector("[data-article]");
progress(article);
toc(article);
share();
codeCopy(article);
wideTables(article);
filter();
