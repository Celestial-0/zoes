// From crates/pocket/src/chat/transcript.rs, chat/user_bubble.rs, chat/markdown.rs, chat/fold.rs, chat/phase.rs, chat/tool_row.rs, chat/meta.rs, chat/todos.rs, chat/permission.rs, chat/working.rs and crates/chat/src/rows.rs (top_gap, phase_title).
import { cls, esc, icon, providerIcon, BRANDS } from "./base.js";
import { gradientSpinner, metaDiff, seal, spinner, sweep } from "./status.js";

/** chat/working.rs `format_elapsed`: 12s, 3m 4s, 1h 2m, 1d 3h. */
export const elapsed = (s) =>
	s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : s < 86400 ? `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m` : `${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h`;

const live = (text) => sweep(text, { base: "text-4", peak: "text", period: 2200 });

const inline = (s) =>
	esc(s)
		.replace(/`([^`]+)`/g, "<code>$1</code>")
		.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");

/** chat/markdown.rs, the subset a landing page needs: paragraphs, "- " lists, ``` blocks, `code` and **strong**. 14/24 TEXT_BODY. */
export const agentText = (md) => {
	const out = [];
	for (const block of md.trim().split(/\n{2,}/)) {
		if (block.startsWith("```")) out.push(`<pre><code>${esc(block.replace(/^```\w*\n?|\n?```$/g, ""))}</code></pre>`);
		else if (/^- /.test(block)) out.push(`<ul>${block.split("\n").map((l) => `<li>${inline(l.replace(/^- /, ""))}</li>`).join("")}</ul>`);
		else out.push(`<p>${inline(block)}</p>`);
	}
	return `<div class="z-md">${out.join("")}</div>`;
};

/** user_bubble.rs: right-aligned, max 78% of the column, BUBBLE with a HAIRLINE border, radius 16, 14.5/22; copy and the time under it. */
export const userBubble = (text, { time = "10:04", pending = false } = {}) =>
	`<div class="${cls("z-prompt", pending && "z-pending")}"><div class="z-bubble">${esc(text)}</div><div class="z-prompt-meta"><span class="z-action">${icon("copy", 15, "text-4")}</span><span>${esc(time)}</span></div></div>`;

/** tool_row.rs `badge`: two letters on the language's colour. */
const BADGES = { rs: ["RS", "#c2410c"], ts: ["TS", "#3178c6"], tsx: ["TS", "#3178c6"], md: ["MD", "#3e8ef7"], toml: ["TM", "#9c4221"], json: ["JS", "#8b8b94"], swift: ["SW", "#f05138"] };

/** tool_row.rs `file_chip`: badge, then the file's name in the code font on FILL_4. */
export const fileChip = (path, failed = false) => {
	const [ext, colour] = BADGES[path.split(".").pop().toLowerCase()] ?? ["", "#8b8b94"];
	return `<span class="${cls("z-file-chip", failed && "z-failed")}"><i style="background:${colour}">${ext}</i><span class="z-truncate">${esc(path.split("/").pop())}</span></span>`;
};

/**
 * tool_row.rs: a verb in TEXT_3 (shimmering while running), then its file chip, text or raw argument.
 * Verbs: Read, Edit (Edited once done), Create, Find, Fetch, Skill, Stop, Watch. A shell call has no verb: pass `text` (its description) or `code` (its command).
 * @example toolRow({ verb: "Edited", file: "src/restore.ts", added: 12, removed: 3 })
 */
export const toolRow = ({ verb = "", file, text, code, added, removed, state = "ok" }) => {
	const v = verb ? (state === "running" ? live(verb) : `<span class="${cls("z-verb", state === "failed" && "z-failed")}">${esc(verb)}</span>`) : "";
	const arg = file ? fileChip(file, state === "failed") + (added != null ? metaDiff(added, removed, 12.5) : "") : text ? `<span class="z-arg">${esc(text)}</span>` : code ? `<code class="z-raw">${esc(code)}</code>` : "";
	return `<div class="z-tool">${v}${arg}${state === "failed" ? icon("x", 14, "failed") : ""}</div>`;
};

/** A phase's steps hang off its rail (phase.rs `rail`): pl 20, a 1px RAIL spine at 7 and an 8px elbow into each step. */
const railed = (steps) => `<div class="z-rail-steps">${steps.map((s, i) => `<div class="${cls("z-step", i === steps.length - 1 && "z-last")}">${s}</div>`).join("")}</div>`;

/**
 * phase.rs: a headline of what the work did (rows.rs `phase_title`: "Edited a.rs · Ran a command", "Explored the project"),
 * its kind's icon (bulb, pencil, terminal, bot, search, tool) and, when `open`, its steps on the rail.
 */
export const phase = ({ title, glyph = "tool", live: running = false, steps = [] }) =>
	`<div class="z-phase"><div class="z-phase-head">${icon(steps.length ? "chevron-down" : glyph, 14, "text-4")}${running ? live(title) : `<span class="z-verb">${esc(title)}</span>`}</div>${steps.length ? railed(steps.map(toolRow)) : ""}</div>`;

/** fold.rs: the live row, the gradient spinner and "{model} working for {elapsed}" sweeping TEXT_4 to TEXT. */
export const workingRow = ({ model = "Opus 5.5", secs = 7 } = {}) =>
	`<div class="z-fold"><span class="z-fold-slot">${gradientSpinner(11)}</span>${live(`${model} working for ${elapsed(secs)}`)}</div>`;

/** fold.rs: a settled turn, "{who} worked for {elapsed}" in TEXT_3 with the agent's mark and a closed chevron. */
export const settledRow = ({ provider = "claude", secs = 64 } = {}) =>
	`<div class="z-fold z-settled"><span class="z-fold-slot">${providerIcon(provider, 14)}</span><span>${esc(BRANDS[provider]?.short ?? "Agent")} worked for ${elapsed(secs)}</span>${icon("chevron-right", 13, "text-5")}</div>`;

/** meta.rs `end_row`: copy and retry, the changed-files chip, then how long it worked and the time. */
export const endRow = ({ files = 1, added = 0, removed = 0, worked = 64, time = "10:06" } = {}) =>
	`<div class="z-end"><span class="z-action z-30">${icon("copy", 16, "text-4")}</span><span class="z-action z-30">${icon("redo", 16, "text-4")}</span><span class="z-files-chip">${icon("diff-multiple", 14, "text-4")}${files === 1 ? "1 file" : `${files} files`}${metaDiff(added, removed, 12.5)}</span><span class="z-end-stat">${elapsed(worked)}</span><span class="z-end-stat">${esc(time)}</span></div>`;

/**
 * todos.rs: the Tasks card. Done items get the seal and a strike, the active one the spinner in MENTION, pending ones a ring.
 * @example tasksCard([{ label: "Load today's data", state: "done" }, { label: "Train 3 epochs", state: "active" }, { label: "Report the eval loss" }])
 */
export const tasksCard = (items) => {
	const done = items.filter((t) => t.state === "done").length;
	const count = done === items.length ? "Complete" : `${done} of ${items.length}`;
	const mark = (s) => (s === "done" ? seal(16) : s === "active" ? spinner(14, "mention") : '<span class="z-ring"></span>');
	return `<div class="z-tasks"><div class="z-tasks-head">${icon("list", 15, "text-4")}<span class="z-grow">Tasks</span><span class="z-pill">${count}</span></div>${items
		.map((t) => `<div class="${cls("z-task", t.state && `z-${t.state}`)}">${mark(t.state)}<span>${esc(t.label)}</span></div>`)
		.join("")}</div>`;
};

/** permission.rs: verbs and icons for what the agent asks to do. */
const ASKS = { run: ["terminal", "Run"], read: ["file", "Read"], edit: ["pencil", "Edit"], write: ["file-plus", "Write"], search: ["search", "Search"], fetch: ["globe", "Fetch"] };

/**
 * permission.rs: "Allow {tool}?", "{who} is paused until you answer", what it wants, then Deny (esc), Reply and Allow once (⏎).
 * @example permissionCard({ tool: "Bash", who: "Codex", ask: "run", target: "pnpm test --filter app-android" })
 */
export const permissionCard = ({ tool = "Bash", who = "Claude", ask = "run", target = "" } = {}) => {
	const [glyph, verb] = ASKS[ask];
	return `<div class="z-permission">
		<div class="z-permission-head"><span class="z-permission-dot"></span><b>Allow ${esc(tool)}?</b><span class="z-truncate">${esc(who)} is paused until you answer</span></div>
		<div class="z-permission-body">${icon(glyph, 14, "text-2")}<span class="z-permission-verb">${verb}</span><code>${esc(target)}</code></div>
		<div class="z-permission-actions">
			<span class="z-pbtn z-button z-button-ghost z-deny">Deny<kbd class="z-button-kbd">esc</kbd></span>
			<span class="z-pbtn z-button z-button-ghost">Reply</span>
			<span class="z-pbtn z-button z-button-primary z-allow">Allow once<kbd class="z-button-kbd">⏎</kbd></span>
		</div>
	</div>`;
};

/** rows.rs `top_gap`: what sits above each kind of row. */
const GAP = { user: 14, phase: 0, working: 0, settled: 0, tasks: 12, permission: 8, text: 10 };

/**
 * transcript.rs: rows at px 32, the column `width` wide (WIDTH 880). Items are `{ kind, ...props }` where kind is
 * user, text, phase, tool, working, settled, end, tasks, permission or html.
 * @example transcript([{ kind: "user", text: "Fix the stale terminal" }, { kind: "phase", title: "Explored the project", glyph: "search" }, { kind: "working", model: "Opus 5.5", secs: 12 }])
 */
export const transcript = (items, { width = 880 } = {}) =>
	`<div class="z-ui z-transcript" style="--cw:${width}px">${items
		.map((it, i) => {
			const body =
				it.kind === "user" ? userBubble(it.text, it)
				: it.kind === "text" ? agentText(it.md)
				: it.kind === "phase" ? phase(it)
				: it.kind === "tool" ? toolRow(it)
				: it.kind === "working" ? workingRow(it)
				: it.kind === "settled" ? settledRow(it)
				: it.kind === "end" ? endRow(it)
				: it.kind === "tasks" ? tasksCard(it.items)
				: it.kind === "permission" ? permissionCard(it)
				: it.html;
			return `<div class="z-turn-row" style="padding-top:${i === 0 ? 16 : GAP[it.kind] ?? 6}px"><div class="z-turn-inner">${body}</div></div>`;
		})
		.join("")}</div>`;

