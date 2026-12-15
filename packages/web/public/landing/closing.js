const closing = document.querySelector(".closing");
const agents = closing.querySelectorAll(".closing-agent");
const motion = matchMedia("(prefers-reduced-motion: no-preference) and (hover: hover) and (pointer: fine)");

if (!/Mac/i.test(navigator.platform)) {
	const download = closing.querySelector(".s-btn-primary");
	download.href = "#download";
	download.textContent = "Download Zoes";
	closing.querySelector(".s-small").textContent = "Free and open source, for macOS, Linux and Windows.";
}

for (const layer of closing.querySelectorAll(".closing-stars i")) {
	layer.style.boxShadow = Array.from({ length: 58 }, () =>
		`${(Math.random() * 100).toFixed(2)}cqw ${(Math.random() * 100).toFixed(2)}cqh`
	).join(",");
}

let visible = false;
function update() {
	closing.toggleAttribute("data-live", visible && !document.hidden);
}
new IntersectionObserver(([entry]) => {
	visible = entry.isIntersecting;
	update();
}).observe(closing);
document.addEventListener("visibilitychange", update);

closing.addEventListener("pointermove", (event) => {
	if (!motion.matches || !closing.hasAttribute("data-live") || event.pointerType === "touch") return;
	const rect = closing.getBoundingClientRect();
	const x = (event.clientX - rect.left) / rect.width - 0.5;
	const y = (event.clientY - rect.top) / rect.height - 0.5;
	agents.forEach((agent, i) => {
		const depth = 10 + (i % 3) * 6;
		agent.style.translate = `${x * depth}px ${y * depth}px`;
	});
});
closing.addEventListener("pointerleave", () => {
	for (const agent of agents) agent.style.translate = "";
});
