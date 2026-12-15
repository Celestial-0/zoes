// From crates/pocket/src/chat/composer.rs, composer.rs (prompt_bar, pill), composer/model_menu.rs, chat/composer/{prompt_box,access_pill,attachments,send_button}.rs, composer/launch.rs and modals/new_session/{page,picker}.rs.
import { cls, esc, icon, providerIcon } from "./base.js";
import { repoTile, machineGlyph } from "./sidebar.js";

/** chat/composer.rs placeholders. */
export const PLACEHOLDER = { idle: "Ask, build, / for commands, @ for files", working: "Send a follow-up into this turn…", stopping: "Queue a follow-up…" };

/** composer/launch.rs access labels; "Full" reads in WAITING_TEXT. */
export const ACCESS = ["Agent's settings", "Ask", "Edits", "Auto", "Full"];

const chev = () => icon("chevron-down", 12, "text-4");

/** send_button.rs: 34px circle; FILL_4 with a TEXT_4 arrow while empty, TEXT with an ON_TEXT arrow when ready, a stop square while working. */
const send = (state, ready) =>
	state === "working"
		? `<span class="z-send z-ready"><i class="z-stop"></i></span>`
		: `<span class="${cls("z-send", ready && "z-ready")}">${icon("arrow-up", 16)}</span>`;

const accessPill = (provider, access) => {
	const fixed = provider === "pi" || provider === "omp";
	return `<span class="${cls("z-cpill", (fixed || access === "Full") && "z-full")}">${icon("shield", 14, "text-2")}<b>${fixed ? "Full" : esc(access)}</b>${fixed ? "" : chev()}</span>`;
};

/**
 * The chat composer: radius 16 on COMPOSER_SURFACE, the text (14.5/22), then the model pill, the access pill, attach and send.
 * `state` is idle or working; `text` is what's typed, `caret` shows a blinking caret after it.
 * @example composer({ text: "Fix the stale terminal on resume", caret: true, provider: "claude", model: "Opus 5.5", effort: "High" })
 */
export const composer = ({ text = "", caret = false, state = "idle", provider = "claude", model = "Opus 5.5", effort = "High", access = ACCESS[0], focused = caret, width = 904, pills = true, pr = false } = {}) =>
	`<div class="${cls("z-ui z-composer", focused && "z-focus")}" style="--cw:${width}px"><div class="z-input">${
		text ? esc(text) : `<span class="z-placeholder">${PLACEHOLDER[state]}</span>`
	}${caret ? '<i class="z-caret"></i>' : ""}</div><div class="z-bar">${
		pills
			? `<span class="z-cpill">${providerIcon(provider, 16)}<b>${esc(model)}</b><span class="z-effort">${esc(effort)}</span>${chev()}</span>${accessPill(provider, access)}`
			: ""
	}<span class="z-grow"></span>${pr ? `<span class="z-attach">${icon("pull-request", 16, "text-2")}</span>` : ""}<span class="z-attach">${icon("plus", 17, "text-2")}</span>${send(state, !!text)}</div></div>`;

/** chat/composer.rs footer: the branch (worktree 13 + code font 11.5), then the hint ("Working · esc to stop") right-aligned in TEXT_4. */
export const composerFooter = ({ branch = "main", hint = "" } = {}) =>
	`<div class="z-ui z-composer-foot">${icon("worktree", 13, "text-3")}<span class="z-mono z-branch">${esc(branch)}</span><span class="z-grow"></span><span class="z-hint">${esc(hint)}</span></div>`;

/** ui::menu_chip: h 30, radius 8, FILL_2, ending in a chevron. */
const chip = (inner) => `<span class="z-chip">${inner}${chev()}</span>`;

/**
 * modals/new_session/page.rs: "What should we build next?", the composer (max 600), then machine · project · checkout and branch chips.
 * @example newSession({ machine: { name: "This Mac" }, project: "app-android", branch: "main" })
 */
export const newSession = ({ machine = { name: "This Mac" }, project = "app-android", checkout = "worktree", branch = "main", text = "", caret = false, provider = "claude", model } = {}) =>
	`<div class="z-ui z-new-session"><h3>What should we build next?</h3>${composer({ text, caret, width: 600, provider, model, pr: true })}<div class="z-chips">${chip(
		`${machineGlyph(machine)}<b>${esc(machine.name)}</b>`,
	)}<i>·</i>${chip(project ? `${repoTile(project, 16)}<b>${esc(project)}</b>` : `${icon("folder", 14, "text-3")}<b>No project</b>`)}<i>·</i>${chip(
		checkout === "local" ? `${icon("laptop", 14, "text-3")}<b>Local</b>` : `${icon("worktree", 14, "text-3")}<b>Worktree</b>`,
	)}${chip(`${icon("branch", 14, "text-3")}<b class="z-mono">${esc(branch)}</b>`)}<span class="z-grow"></span><span class="z-esc">esc to cancel</span></div></div>`;
