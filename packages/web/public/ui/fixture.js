// Demo data, after .ui-review/fixture/fixture.ts (the fake repos the app's own captures use): never real projects. Frozen: every section tells this one story.

/** The machines: This Mac first, then hosts in Settings order, each in its ACCENT_SWATCHES colour by position (machines.rs). */
export const MACHINES = [
	{ name: "This Mac", icon: "laptop" },
	{ name: "devbox", icon: "server", color: "host-1" },
	{ name: "studio-mini", icon: "server", color: "host-2" },
];

/** The sidebar's projects. Rows carry the session's title; `branch` is what the chat footer and palette show. */
export const PROJECTS = [
	{
		name: "app-android",
		rows: [
			{ title: "Split restore hook into two files", branch: "refactor/restore-hook", provider: "claude", state: "working", added: 42, removed: 17, selected: true },
			{ title: "Fix stale terminal reveal", branch: "fix/restore-handoff", provider: "codex", state: "needs", added: 12, removed: 9 },
			{ title: "Crash on resume after OTA", branch: "fix/ota-resume", provider: "codex", state: "done", added: 84, removed: 51 },
			{ title: "Upgrade to RN 0.81", branch: "chore/rn-081", provider: "codex", state: "failed", added: 3, removed: 3 },
			{ title: "Add haptics to approval sheet", branch: "feat/haptics", provider: "claude", added: 21, removed: 2 },
		],
	},
	{ name: "app-ios", rows: [{ title: "Fix keyboard inset", branch: "fix/keyboard-inset", provider: "codex", state: "needs" }] },
	{ name: "app-hook", rows: [{ title: "Retry webhook deliveries", branch: "feat/webhook-retry", provider: "claude", state: "working", added: 33, removed: 4 }] },
	{ name: "marketing", rows: [{ title: "Draft launch post", kind: "local", provider: "codex", state: "working" }] },
];

/** The selected session's turn so far, as `transcript()` items. */
export const CHAT = [
	{ kind: "user", text: "Split the restore hook into two files: one that reads the saved state, one that replays it.", time: "10:04" },
	{ kind: "text", md: "I'll read the hook and its callers first, then split it so each file has one job." },
	{ kind: "phase", title: "Explored the project", glyph: "search", steps: [{ verb: "Read", file: "src/hooks/useRestore.ts" }, { verb: "Find", text: "useRestore" }, { verb: "Read", file: "src/terminal/reveal.ts" }] },
	{ kind: "phase", title: "Edited useRestore.ts · Ran a command", glyph: "pencil", steps: [{ verb: "Edited", file: "src/hooks/useRestore.ts", added: 12, removed: 31 }, { verb: "Create", file: "src/hooks/readSaved.ts" }, { text: "Run the restore tests" }] },
	{ kind: "tasks", items: [{ label: "Split the hook", state: "done" }, { label: "Move the replay into its own file", state: "active" }, { label: "Run the restore tests" }] },
	{ kind: "working", model: "Opus 5.5", secs: 48 },
];

/** The same session's uncommitted files and the diff shown beside it. */
export const CHANGES = {
	branch: "refactor/restore-hook",
	changes: [
		{ path: "src/hooks/useRestore.ts", status: "M", selected: true },
		{ path: "src/hooks/readSaved.ts", status: "A" },
		{ path: "src/hooks/replay.ts", status: "A" },
		{ path: "src/terminal/reveal.ts", status: "M" },
		{ path: "src/hooks/legacyRestore.ts", status: "D" },
	],
};

export const DIFF = {
	path: "src/hooks/useRestore.ts",
	added: 12,
	removed: 31,
	lines: [
		["hunk", "@@ -1,14 +1,9 @@ import { useEffect } from \"react\";"],
		["ctx", "import { useEffect } from \"react\";", 1, 1],
		["del", "import { load, parse, migrate } from \"../store\";", 2, null],
		["add", "import { ⟦readSaved⟧ } from \"./readSaved\";", null, 2],
		["add", "import { ⟦replay⟧ } from \"./replay\";", null, 3],
		["ctx", "", 3, 4],
		["ctx", "export function useRestore(term: Terminal) {", 4, 5],
		["ctx", "  useEffect(() => {", 5, 6],
		["del", "    const raw = load(term.id);", 6, null],
		["del", "    const saved = migrate(parse(raw));", 7, null],
		["add", "    const saved = ⟦readSaved(term.id)⟧;", null, 7],
		["ctx", "    if (!saved) return;", 8, 8],
		["del", "    term.write(saved.buffer);", 9, null],
		["del", "    term.reveal();", 10, null],
		["add", "    ⟦replay(term, saved)⟧;", null, 9],
		["ctx", "  }, [term]);", 11, 10],
	],
};

export const TERMINAL = [
	[["~/code/app-android ", "text-3"], ["refactor/restore-hook", "syn-fn"]],
	[["$ ", "text-3"], "pnpm test --filter app-android restore"],
	"",
	[["✓", "success-text"], " readSaved returns null for a missing session ", ["(3 ms)", "text-4"]],
	[["✓", "success-text"], " replay writes the buffer before revealing ", ["(5 ms)", "text-4"]],
	[["✓", "success-text"], " useRestore restores once per terminal ", ["(11 ms)", "text-4"]],
	"",
	[["Tests  ", "text-3"], ["3 passed", "success-text"], " (3)"],
	[["$ ", "text-3"]],
];

/** Board columns; keys are the project's first three letters and a number (board/logic.rs). */
export const BOARD = [
	{ col: "todo", cards: [
		{ key: "APP-21", title: "Show a toast when a restore is skipped", priority: 3, labels: ["Feature"], project: "app-android", action: "Start…", ago: "2h" },
		{ key: "APP-19", title: "Document the restore flow", priority: 4, labels: ["Docs"], project: "app-android", ago: "1d" },
	] },
	{ col: "working", cards: [
		{ key: "APP-17", title: "Split restore hook into two files", agent: "claude", priority: 2, project: "app-android", added: 42, removed: 17 },
		{ key: "APP-18", title: "Retry webhook deliveries", agent: "claude", priority: 1, labels: ["Bug"], project: "app-hook", added: 33, removed: 4 },
	] },
	{ col: "needs", cards: [{ key: "APP-16", title: "Fix stale terminal reveal", agent: "codex", priority: 2, labels: ["Bug"], project: "app-android", note: "Asked", action: "Answer" }] },
	{ col: "review", cards: [{ key: "APP-14", title: "Crash on resume after OTA", agent: "codex", priority: 1, labels: ["Bug"], project: "app-android", pr: 214 }] },
];

/** Palette results for an empty query. */
export const PALETTE = [
	{ label: "Up next", rows: [
		{ lead: { waiting: true }, title: "Fix stale terminal reveal", detail: "app-android · fix/restore-handoff · Codex · Needs you", selected: true },
		{ lead: { waiting: true }, title: "Fix keyboard inset", detail: "app-ios · fix/keyboard-inset · Codex · Needs you" },
	] },
	{ label: "Sessions", rows: [{ lead: { icon: "session" }, title: "Split restore hook into two files", detail: "app-android · refactor/restore-hook · Claude Code · Working" }] },
	{ label: "Actions", rows: [
		{ lead: { icon: "sparkle" }, title: "New session in app-android" },
		{ lead: { icon: "split-right" }, title: "Open selected in a split" },
		{ lead: { icon: "radar" }, title: "Go to Activity" },
	] },
];

/** The iPhone's Sessions tab for this Mac. */
export const PHONE = {
	mac: "MacBook Pro",
	upNext: [
		{ title: "Fix stale terminal reveal", provider: "codex", status: "needs", meta: ["app-android", "fix/restore-handoff"], ask: "pnpm test --filter app-android" },
		{ title: "Fix keyboard inset", provider: "codex", status: "needs", meta: ["app-ios"] },
	],
	working: [
		{ title: "Split restore hook into two files", provider: "claude", status: "working", meta: ["app-android"] },
		{ title: "Retry webhook deliveries", provider: "claude", status: "working", meta: ["app-hook"] },
	],
	recent: [{ title: "Crash on resume after OTA", provider: "codex", meta: ["app-android", "+84 −51"], ago: "22m" }],
};
