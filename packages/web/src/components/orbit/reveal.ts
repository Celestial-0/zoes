const motion = matchMedia("(prefers-reduced-motion: no-preference)");
const styles = getComputedStyle(document.documentElement);

function enter(node: Element, transform = "translateY(20px)", delay = 0, duration = 600) {
	const easing = styles.getPropertyValue("--ease-out") || "ease-out";
	node.animate([{ opacity: 0, transform }, { opacity: 1, transform: "none" }],
		{ duration, delay, easing, fill: "backwards" });
}

function stagger(root: Element, selector: string, transform: string, delay = 0) {
	root.querySelectorAll(selector).forEach((item, i) => enter(item, transform, delay + i * 65));
}

function reveal(node: Element) {
	if (node.matches(".tasks")) {
		stagger(node, "button", "translateY(14px) scale(.92)");
	} else if (node.matches(".desktop")) {
		enter(node, "translateY(36px) scale(.97)", 0, 780);
	} else if (node.matches(".flow")) {
		stagger(node, "img", "translateX(-16px) rotate(-9deg) scale(.9)");
		enter(node.querySelector("svg")!, "none", 110);
		enter(node.querySelector(".window")!, "translateX(18px)", 260);
		stagger(node, ".z-drow", "translateX(-12px)", 350);
	} else if (node.matches(".visual .window")) {
		enter(node, "translateY(24px) scale(.95)");
		stagger(node, ".z-menu-row, .rewind .z-button", "translateY(8px)", 160);
		stagger(node, ".z-strip-bars i", "translateY(6px)", 350);
		node.querySelectorAll(".usage").forEach((row, i) => {
			const delay = 160 + i * 400;
			const easing = styles.getPropertyValue("--move") || "ease-in-out";
			row.querySelector(".meter div")!.animate([{ clipPath: "inset(0 100% 0 0)" }, { clipPath: "inset(0)" }],
				{ duration: 600, delay, easing, fill: "backwards" });
			enter(row.querySelector("b + span")!, "translateY(4px)", delay + 380);
		});
	} else if (node.matches(".mobile-art")) {
		enter(node.querySelector(".z-phone")!, "translateY(15%) rotate(-6deg)", 0, 850);
		stagger(node, "img", "translateY(25%) rotate(-12deg)", 180);
	} else if (node.matches("#download img")) {
		enter(node, "scale(1.08)", 0, 950);
	} else {
		enter(node);
	}
}

if (motion.matches && "IntersectionObserver" in window) {
	const observer = new IntersectionObserver((entries) => {
		for (const { target, isIntersecting } of entries) {
			if (!isIntersecting) continue;
			observer.unobserve(target);
			target.removeAttribute("data-waiting");
			if (motion.matches && !target.matches(":focus-within")) reveal(target);
		}
	}, { rootMargin: "0px 0px -88px" });

	const sections = document.querySelectorAll(`
		#features > h2, #features > p, #features > a, .tasks, .desktop,
		.tools .copy, .flow, .tools article > h3, .tools article > p, .visual .window,
		#mobile .copy, .mobile-art, #download > img, #download > div, .s-footer-grid
	`);
	sections.forEach(node => {
		node.setAttribute("data-waiting", "");
		observer.observe(node);
	});
}
