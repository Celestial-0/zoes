const map = document.querySelector(".hero-map");
const stage = document.querySelector(".hero-stage");
const copy = document.querySelector(".hero-copy");
const canvas = map.querySelector("canvas");
const ctx = canvas.getContext("2d");
const tokens = getComputedStyle(map);
const work = [1, 2, 3, 4, 5].map((i) => tokens.getPropertyValue("--z-work-" + i).trim());
const amber = tokens.getPropertyValue("--z-waiting").trim();
const ink = tokens.getPropertyValue("--site-bg").trim();

function rect(x, y, w, h, color) {
	ctx.fillStyle = color;
	ctx.fillRect(x, y, w, h);
}

function line(x, y, u, v, color) {
	ctx.strokeStyle = color;
	ctx.beginPath();
	ctx.moveTo(x, y);
	ctx.lineTo(u, v);
	ctx.stroke();
}

function stops(gradient, colors) {
	colors.forEach((color, i) => gradient.addColorStop(i / (colors.length - 1), color));
	return gradient;
}

function light(x, y, r, color) {
	const glow = ctx.createRadialGradient(x, y, 0, x, y, r);
	rect(x - r, y - r, 2 * r, 2 * r, stops(glow, [color, color.slice(0, 7) + "00"]));
}

function matrix(x, y, size, color) {
	ctx.fillStyle = color;
	ctx.beginPath();
	for (let i = 0; i < 9; i++) {
		const u = x + ((i % 3) - 1) * size;
		const v = y + (Math.floor(i / 3) - 1) * size;
		ctx.moveTo(u, v);
		ctx.arc(u, v, size * 0.26, 0, 2 * Math.PI);
	}
	ctx.fill();
}

function grid(w, h, small, wide) {
	const left = copy.offsetLeft;
	const columns = Number(tokens.getPropertyValue("--site-columns"));
	const cell = (w - 2 * left) / columns;
	if (cell <= 0) return;
	const top = parseFloat(tokens.getPropertyValue(small ? "--site-space-4" : "--site-space-6"));
	const tone = small ? "#b7c8ff10" : "#b7c8ff1b";
	for (let x = left % cell; x < w; x += cell) rect(Math.round(x), 0, 1, h, tone);
	for (let y = top; y < h; y += cell) rect(0, Math.round(y), w, 1, tone);

	function mark(col, row, color, label, length = 0) {
		const x = Math.round(left + col * cell);
		const y = Math.round(top + row * cell);
		rect(x - 5, y, 11, 1, color);
		rect(x, y - 5, 1, 11, color);
		if (length) rect(x + Math.sign(length) * 10, y, length, 1, color + "99");
		if (label) {
			ctx.fillStyle = "#a4aecf99";
			ctx.fillText(label, x + 10, y + 19);
		}
	}
	if (!small && copy.offsetTop < 56) return;
	mark(0, 0, work[0], small ? "" : "[app-android]", small ? 28 : 56);
	mark(columns, 0, work[4], "", small ? -28 : -56);
	if (small) {
		mark(columns, 2, amber);
		mark(columns, 4, work[1]);
		return;
	}
	rect(left - 72, top + 2 * cell, 60, 1, work[2] + "99");
	mark(3, 0, work[2], "[worktree]");
	mark(4, 0, work[2], "[pocketd]");
	if (wide) {
		for (let i = 0; i < 5; i++) {
			const x = left + cell + 14 + i * 5;
			line(x, top + 20, x + 4, top + 11, work[2] + "88");
		}
		if (top + 5 * cell > copy.offsetTop + copy.offsetHeight) mark(0, 5, work[1], "[⌘K]", 44);
		mark(3, 2, amber);
		mark(3, 4, work[3]);
	} else {
		mark(1, 0, work[1], cell > 90 ? "[⌘K]" : "");
	}
	mark(5, 0, work[0], "", 32);
	mark(8, 0, work[4], "", -50);
	matrix(left + cell * 2 + 20, top + 18, 5, work[1] + "80");
	ctx.save();
	ctx.translate(left + cell * 3 - 22, top + 21);
	ctx.strokeStyle = work[1] + "80";
	ctx.stroke(new Path2D("M0 -10L9 -5V5L0 10L-9 5V-5ZM-9 -5L0 0L9 -5M0 0V10"));
	ctx.restore();
}

function draw() {
	const w = map.clientWidth;
	const h = map.clientHeight;
	const small = matchMedia("(max-width: 759px)").matches;
	const wide = matchMedia("(min-width: 1280px)").matches;
	const ratio = Math.min(devicePixelRatio, 2);
	canvas.width = w * ratio;
	canvas.height = h * ratio;
	ctx.scale(ratio, ratio);
	ctx.font = "10px " + tokens.getPropertyValue("--site-mono");
	let seed = 37;
	const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
	const edge = small ? 0 : wide ? stage.offsetLeft : copy.offsetLeft + copy.offsetWidth;
	const span = small ? w : stage.offsetLeft + stage.offsetWidth - edge;
	const base = stage.offsetTop;
	const height = small ? parseFloat(tokens.getPropertyValue("--site-sky")) : wide ? base : copy.offsetHeight;
	const sky = base - height;
	const sx = edge + span * 0.65;
	const sy = Math.round(sky + height * (wide || small ? 0.54 : 0.4));
	const radius = Math.round(Math.min(height * 0.32, span * 0.16));

	// Keep the horizon attached to the top of the live window as the copy wraps.
	const skyColor = ctx.createLinearGradient(0, sky, 0, base);
	rect(0, sky, w, height, stops(skyColor, ["#44378100", "#46377999", "#f9958c", "#100f1d"]));
	light(sx, sy, radius * 2.35, "#ff8f62bb");
	for (let i = 0; i < span * 0.45; i++) {
		const x = edge + random() * span;
		const y = sky + random() * height * 0.7;
		const size = random() ** 5 + 0.6;
		rect(x, y, size, size, work[i % 5] + "ac");
	}
	const sun = stops(ctx.createLinearGradient(0, sy - radius, 0, sy + radius), ["#fff2cb", work[4], work[3]]);
	for (let i = -radius; i < radius; i++) {
		const half = Math.sqrt(radius ** 2 - i ** 2);
		if (i < -radius * 0.25 || i % 4) rect(sx - half, sy + i, 2 * half, 1, sun);
	}
	for (let i = 0; i < 95; i++) {
		const x = edge + random() * span;
		const y = sy + (random() - 0.5) * height * 0.48;
		rect(x, y, random() * 75, random() * 2, work[3] + "52");
	}

	const ramp = stops(ctx.createLinearGradient(edge, 0, w, 0), work);
	const rock = ["#946694", "#563e78", "#302951", "#101124"];
	for (const [layer, color] of rock.entries()) {
		const face = stops(ctx.createLinearGradient(edge, 0, w, 0), ["#1f2351", color, "#262547"]);
		const mist = stops(ctx.createLinearGradient(0, sy, 0, base + 90), [color + "00", color, "#101124"]);
		let rough = 0;
		for (let x = edge - 120; x < w; x += 2) {
			const t = (x - edge) / span;
			rough = rough * 0.93 + (random() - 0.5) * 5;
			const slope = 0.11 * Math.sin(t * 13 + layer * 2) + 0.033 * Math.sin(t * 35 + layer);
			const y = Math.floor(sy + (base - sy) * (0.32 + layer * 0.25 + slope * 1.4 - Math.abs(t - 0.65) * 0.56) + rough);
			rect(x, y, 2, base + 220 - y, face);
			rect(x, y, 2, base + 220 - y, mist);
			rect(x, y, 2, random() * 2, work[layer + 1] + "88");
			for (let i = 0; i < 6; i++) rect(x, y + random() ** 2 * 28, 1, 1, "#ecdcff66");
		}
	}

	skyline(edge, span, sky, height, small, ramp, random);

	const fade = ctx.createLinearGradient(edge - 48, 0, edge + 80, 0);
	ctx.globalCompositeOperation = "destination-in";
	rect(0, 0, w, h, small ? ink : stops(fade, ["transparent", ink]));
	if (wide) {
		const right = edge + span;
		const fade = ctx.createLinearGradient(right, 0, right + span * 0.25, 0);
		rect(0, 0, w, h, stops(fade, [ink, "transparent"]));
	}
	const tail = ctx.createLinearGradient(0, base + 80, 0, base + 210);
	rect(0, 0, w, h, stops(tail, [ink, "transparent"]));
	ctx.globalCompositeOperation = "source-over";

	terrain(w, h, small, wide, ramp);
	ctx.globalAlpha = 1;
	grid(w, h, small, wide);
}

function skyline(edge, span, sky, height, small, ramp, random) {
	const nodes = [
		[0.18, 0.54, "[THIS MAC]", work[0]],
		[0.43, 0.33, "[DEVBOX]", work[2]],
		[0.885, 0.47, "[STUDIO-MINI]", work[4]],
	].map(([u, v, name, color]) => [Math.round(edge + span * u), Math.round(sky + height * v), name, color]);

	for (const [i, pulse] of map.querySelectorAll("i").entries()) {
		const [x, y, , color] = nodes[i];
		const [u, v] = nodes[i + 1];
		line(x, y, u, v, ramp);
		const fork = Math.round((u + x) / 2);
		const join = Math.round((y + v) / 2);
		line(fork, join, fork, join + 32, color + "88");
		line(fork, join + 32, fork - 42, join + 74, color + "88");
		rect(fork - 2, join - 2, 4, 4, color);
		rect(fork - 44, join + 72, 4, 4, color);
		pulse.style.cssText = `translate:${x}px ${y}px;--dx:${u - x}px;--dy:${v - y}px;color:${color}`;
	}
	for (const [x, y, name, color] of nodes) {
		const s = small ? 0.68 : 1;
		ctx.save();
		ctx.translate(x, y);
		ctx.scale(s, s);
		for (let i = 0; i < 38; i++) {
			const dx = Math.floor((random() - 0.5) * Math.min(span * 0.32, 230));
			const top = Math.round(30 + random() * 50 + Math.abs(dx) * 0.65);
			const width = Math.ceil(random() * 18);
			rect(dx, top, width, height, "#17152c");
			rect(dx, top, width, 1, color + "99");
			rect(dx, top, 2, 92, "#363054");
			for (let j = 0; j < 18; j++) {
				const row = top + 5 + j * 6;
				if (random() > 0.45) rect(dx + 2, row, Math.min(4, width), 1, color + "bb");
				if (width > 10 && random() > 0.5) rect(dx + 8, row, 2, 1, color);
			}
		}
		rect(-1, 0, 2, 40, "#141129");
		rect(-1, 0, 1, 40, color);
		rect(-7, 14, 1, 12, "#100e26");
		rect(-8, 13, 3, 2, amber);
		rect(-10, 25, 20, 95, "#252243");
		rect(-17, 33, 34, height, "#0d0f21");
		rect(11, 33, 6, height, "#353252");
		rect(16, 33, 1, 80, color);
		rect(20, 62, 5, 80, "#0d0f21");
		rect(21, 63, 1, 62, color);
		rect(-17, 33, 28, 2, color);
		matrix(-3, 48, 5, color);
		for (let i = 65; i < height; i += 7) rect(-13, i, 20, 2, color + "88");
		light(0, 0, 18, color);
		rect(-2, -2, 4, 4, "white");
		if (!small) {
			ctx.textAlign = "center";
			ctx.shadowColor = ink;
			ctx.shadowBlur = 4;
			ctx.fillStyle = "white";
			ctx.fillText(name, 0, -14);
		}
		ctx.restore();
	}
}

function terrain(w, h, small, wide, ramp) {
	// Dot rows project outwards from the valley floor.
	const foot = h - Math.min(104, Math.max(48, h * 0.08));
	const field = ctx.createLinearGradient(0, foot - 90, 0, foot + 135);
	rect(0, foot - 90, w, 225, stops(field, ["transparent", "#171932", "#0c0c1600"]));
	// Batch by opacity so the gradient is painted only once per shade.
	const dots = Array.from({ length: 16 }, () => new Path2D());
	for (let row = 0; row < (small ? 32 : 54); row++) {
		const step = 3 + row * 0.095;
		for (let x = 0; x < w; x += step) {
			const t = x / w;
			const wave = Math.sin(t * 11 + row * 0.052) * 44 + Math.sin(t * 19 - row * 0.05) * 21;
			const y = foot + wave + row * row * 0.085 - (small ? 0 : 60 * (1 - t) ** 3);
			const size = 0.65 + row * 0.03;
			const shade = small ? 0.6 : Math.min(1, Math.max(0, (y - foot + 32) / 55, wide ? (0.51 - t) * 6 : 0));
			const alpha = (0.18 + 0.78 * Math.sin(row * 0.13 + t * 4) ** 4) * Math.min(1, t * 2.5) * shade;
			if (y < h) dots[Math.round(alpha * 15)].rect(x, y, size, size);
		}
	}
	ctx.fillStyle = ramp;
	for (let i = 1; i < dots.length; i++) {
		ctx.globalAlpha = i / 15;
		ctx.fill(dots[i]);
	}
}

const observer = new ResizeObserver(draw);
observer.observe(map);
observer.observe(stage);
observer.observe(copy);
