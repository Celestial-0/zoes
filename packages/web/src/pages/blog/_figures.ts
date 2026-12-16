import * as ui from "../../lib/ui.js";

const f = ui.fixture;

export type Figure = { html: string; caption: string };

const panel = (html: string, cls = "") => `<div class="z-ui b-panel ${cls}">${html}</div>`;

const windowed = (sidebar: string, main: string) => ui.appWindow({ sidebar, main });

const dock = (inner: string) => `<div class="b-fill">${inner}</div>`;

const composerDock = (state = "working") =>
	`<div class="b-dock"><div>${ui.composer({ state })}${ui.composerFooter({ branch: "refactor/restore-hook", hint: state === "working" ? "Working · esc to stop" : "" })}</div></div>`;

const sessionTab = (title: string, state: string) => ui.tabStrip({ tabs: [{ title, state, selected: true }, { panel: "changes" }] });

const parallel: Figure = {
	html: windowed(
		ui.sidebar({ inbox: 2, projects: f.PROJECTS }),
		sessionTab("Split restore hook into two files", "working") + dock(ui.transcript(f.CHAT)) + composerDock(),
	),
	caption: "One repo, several sessions. Each row is a worktree with its own status and diff.",
};

const codex: Figure = {
	html: windowed(
		ui.sidebar({
			inbox: 1,
			projects: [
				{
					name: "app-android",
					rows: [
						{ title: "Fix stale terminal reveal", provider: "codex", state: "needs", added: 12, removed: 9, selected: true },
						{ title: "Crash on resume after OTA", provider: "codex", state: "done", added: 84, removed: 51 },
						{ title: "Split restore hook into two files", provider: "claude", state: "working", added: 42, removed: 17 },
					],
				},
			],
		}),
		sessionTab("Fix stale terminal reveal", "needs") +
			dock(
				ui.transcript([
					{ kind: "user", text: "Fix the stale terminal reveal after a restore, then run the restore tests.", time: "10:02" },
					{ kind: "text", md: "The reveal runs before the buffer is written. I'll swap the order, then run the tests." },
					{ kind: "permission", tool: "Bash", who: "Codex", ask: "run", target: "pnpm test --filter app-android restore" },
				]),
			),
	),
	caption: "Codex and Claude Code side by side, each in its own worktree. Codex is waiting on a permission.",
};

const cleanup: Figure = {
	html: panel(
		ui.terminal({
			tabs: [{ label: "zsh", selected: true }],
			lines: [
				[["~/code/app ", "text-3"], ["main", "syn-fn"]],
				[["$ ", "text-3"], "git worktree list"],
				"/Users/you/code/app                       a1b2c3d [main]",
				"/Users/you/code/app/.claude/worktrees/lint  e4f5a6b [worktree-lint]",
				"/Users/you/.zoes/worktrees/app/fix-auth    7c8d9e0 [fix-auth]",
				"/Users/you/.zoes/worktrees/app/search      1f2a3b4 [search-index]",
				"",
				[["$ ", "text-3"], "git worktree remove ../app-fix-auth"],
				[["$ ", "text-3"]],
			],
		}),
		"b-narrow",
	),
	caption: "git worktree list shows every worktree, whichever tool made it. Paths here are demo data.",
};

const remote: Figure = {
	html: `<div class="b-duo b-duo-move">${panel(ui.sidebar({ machine: f.MACHINES[0]!, projects: [{ name: "app-android", rows: [{ title: "Split restore hook into two files", provider: "claude", state: "moving", added: 42, removed: 17, selected: true }] }] }), "b-short")}<span class="b-arrow" aria-hidden="true">${ui.icon("arrow-right", 20, "text-3")}</span>${panel(ui.sidebar({ machine: f.MACHINES[1]!, projects: [{ name: "app-android", rows: [{ title: "Split restore hook into two files", provider: "claude", state: "working", added: 42, removed: 17, selected: true }] }] }), "b-short")}</div>`,
	caption: "A session started on This Mac, moved to devbox. Other machines sit behind the pill at the top of the sidebar.",
};

const cli: Figure = {
	html: panel(
		ui.terminal({
			tabs: [{ label: "zsh", selected: true }],
			lines: [
				[["$ ", "text-3"], 'id=$(zoes session create --new-worktree --base main --provider claude \\'],
				['    --prompt "Fix the flaky login test and run the test suite")'],
				[["$ ", "text-3"], 'zoes session wait --timeout 45m "$id"; echo $?'],
				[["0", "success-text"]],
				[["$ ", "text-3"], 'zoes session read "$id"'],
				[["$ ", "text-3"]],
			],
		}),
		"b-narrow",
	),
	caption: "Exit 0 is Done, 3 Failed, 4 Needs you, 5 timeout and 6 closed.",
};

const board: Figure = {
	html: panel(ui.board({ columns: f.BOARD, working: 2, limit: 3 }), "b-flush"),
	caption: "The Board: each ticket starts in its own worktree, and Needs you tickets wait for an answer.",
};

const keepRunning: Figure = {
	html: `<div class="b-duo">${panel(ui.sidebar({ inbox: 2, projects: [f.PROJECTS[0]!, f.PROJECTS[2]!] }), "b-tall")}${panel(
		`<div class="b-chips z-ui">${["working", "needs", "done", "failed"].map((s) => `<span class="b-chip">${ui.statusLabel(s, { added: 84, removed: 51 })}</span>`).join("")}</div>`,
		"b-states",
	)}</div>`,
	caption: "Close the window and the sessions keep going. When you come back, the sidebar says which one needs you.",
};

const best: Figure = {
	html: panel(
		`<div class="b-brands z-ui">${Object.keys(ui.BRANDS)
			.map((id) => `<span class="b-brand">${ui.providerIcon(id, 18)}<span>${ui.BRANDS[id as keyof typeof ui.BRANDS].name}</span></span>`)
			.join("")}</div>`,
		"b-flush",
	),
	caption: "The ten agent CLIs Zoes runs. You install the ones you use.",
};

const conductor: Figure = {
	html: windowed(
		ui.sidebar({ projects: [f.PROJECTS[0]!] }),
		ui.tabStrip({ tabs: [{ title: "Crash on resume after OTA", state: "done", selected: true }, { panel: "changes" }] }) +
			`<div class="b-split"><div class="b-split-a">${ui.changesPanel(f.CHANGES)}</div><div class="b-split-b">${ui.diffView(f.DIFF)}</div></div>`,
	),
	caption: "Review beside the session: the changed files, the diff, then commit and open a pull request.",
};

const t3: Figure = {
	html: `<div class="b-duo b-duo-phone">${panel(ui.sidebar({ inbox: 2, projects: f.PROJECTS.slice(0, 2) }), "b-tall")}<div class="b-phone">${ui.framed(ui.phone({ screen: ui.phoneSessions(f.PHONE) }), { width: 393, height: 852, scale: 0.6 })}</div></div>`,
	caption: "The desktop app and the iPhone app show the same sessions.",
};

const crystal: Figure = {
	html: panel(`<div class="b-center">${ui.newSession({ project: "app-android", branch: "main", text: "Retry failed webhook deliveries with backoff", caret: true })}</div>`),
	caption: "The new session page, with Worktree picked.",
};

const free: Figure = {
	html: `<div class="b-duo b-duo-3">${panel(`<div class="b-rail">${ui.rail({ active: "board" })}</div>`, "b-rail-panel")}${panel(
		`<div class="b-menu">${ui.machineMenu({ machines: f.MACHINES, current: "This Mac" })}</div>`,
	)}${panel(ui.terminal({ tabs: [{ label: "zsh", selected: true }], lines: [[["$ ", "text-3"], "zoes project list"], [["$ ", "text-3"]]] }), "b-term-s")}</div>`,
	caption: "Automations, Board, other machines over SSH and the zoes command, all at $0.",
};

const native: Figure = {
	html: windowed(
		ui.sidebar({ inbox: 2, projects: f.PROJECTS }),
		ui.tabStrip({ tabs: [{ title: "Split restore hook into two files", state: "working", selected: true }, { panel: "changes" }, { panel: "terminal" }] }) +
			dock(ui.transcript(f.CHAT)) +
			composerDock(),
	),
	caption: "The window, drawn here from the app's own source: Rust on GPUI, with a Go daemon behind it.",
};

const handoff: Figure = {
	html: `<img class="b-shot" src="/assets/handoff/provider-switch.webp" width="1734" height="907" decoding="async" alt="Zoes carries a chat by cable car between peaks flying the Claude and OpenAI flags at sunset.">`,
	caption: "The chat stays on Claude Code until you send your next message to Codex.",
};

export const FIGURES: Record<string, Figure> = {
	"switch-claude-code-to-codex-same-chat": handoff,
	"run-multiple-claude-code-agents-in-parallel": parallel,
	"run-multiple-codex-agents-git-worktrees": codex,
	"clean-up-coding-agent-worktrees": cleanup,
	"move-claude-code-session-to-remote-server": remote,
	"script-claude-code-codex-from-cli": cli,
	"vibe-kanban-alternative": board,
	"coding-agents-keep-running-after-closing-window": keepRunning,
	"best-tools-run-multiple-coding-agents": best,
	"conductor-alternative": conductor,
	"t3-code-alternative": t3,
	"crystal-alternative": crystal,
	"open-source-agent-workspace-no-paid-tier": free,
	"native-mac-app-coding-agents-rust-gpui": native,
};
