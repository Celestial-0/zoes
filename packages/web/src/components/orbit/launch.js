import * as ui from "../../lib/ui.js";

export const sessions = [
	{
		label: "Plan", avatar: "plan", color: "#ffc889", title: "Fix session restore", provider: "claude", state: "working",
		items: [
			{ kind: "user", text: "I restarted the app and all four chats opened in the same folder. Can you fix it?" },
			{ kind: "text", md: "OpenCode found the bug. Codex is fixing it while Cursor writes a regression test." },
			{ kind: "phase", title: "Checked how sessions reopen", steps: [
				{ verb: "Read", file: "restore.ts" }, { verb: "Read", file: "restore.test.ts" },
			] },
			{ kind: "tasks", items: [
				{ label: "Trace the folder mix-up", state: "done" },
				{ label: "Restore each chat in its worktree", state: "active" },
				{ label: "Test a missing worktree", state: "active" },
			] },
		],
	},
	{
		label: "Trace", avatar: "research", color: "#a5d7ff", title: "Trace the folder mix-up", provider: "opencode", state: "done",
		items: [
			{ kind: "user", text: "Where do the chats lose track of their folders?" },
			{ kind: "phase", title: "Traced a restart with four worktrees", steps: [
				{ code: "git worktree list" }, { verb: "Read", file: "restore.ts" },
			] },
			{ kind: "text", md: "All four sessions saved the right paths. On restart, `restore()` passes `project.root` to every chat. It should use `session.worktree` instead." },
		],
	},
	{
		label: "Fix", avatar: "build", color: "#97edc9", title: "Restore each worktree", provider: "codex", state: "done",
		items: [
			{ kind: "user", text: "Reopen each chat in its saved worktree. Skip folders that no longer exist." },
			{ kind: "phase", title: "Updated session restore", steps: [
				{ verb: "Edited", file: "restore.ts", added: 3, removed: 1 }, { code: "pnpm test restore" },
			] },
			{ kind: "text", md: "**All four chats reopened in their own worktrees.** I removed one worktree and restarted again. The other three still opened." },
		],
	},
	{
		label: "Test", avatar: "write", color: "#d3b5fc", title: "Test a missing worktree", provider: "cursor", state: "done",
		items: [
			{ kind: "user", text: "Add a test for deleting a worktree while the app is closed." },
			{ kind: "phase", title: "Added a regression test", steps: [
				{ verb: "Edited", file: "restore.test.ts", added: 6, removed: 0 }, { code: "pnpm test restore" },
			] },
			{ kind: "text", md: "The test creates two sessions, deletes the first worktree, then checks that the second chat opens in its own folder. **It fails on main and passes with the fix.**" },
		],
	},
	{
		label: "Review", avatar: "zoes", color: "#ffb6ce", title: "Review session restore", provider: "codex", state: "done",
		items: [
			{ kind: "user", text: "Review PR #482. Will each session reopen in its own worktree?" },
			{ kind: "phase", title: "Reviewed two files", steps: [
				{ verb: "Read", file: "restore.ts" }, { verb: "Read", file: "restore.test.ts" },
			] },
			{ kind: "text", md: "**The fix looks good.** Each session now reopens in its saved worktree. If the folder was deleted, the app skips that session and restores the rest." },
			{ kind: "text", md: "I asked for a test that removes one worktree before restarting. The new test passes." },
		],
	},
];

const rows = sessions.map(({ title, state }, i) => ({ title, state, selected: i === 0 }));
const strip = ui.tabStrip({ interactive: true, tools: false, tabs: [
	{ title: rows[0].title, selected: true }, { glyph: "diff-multiple", title: "Diff" }, { glyph: "github-mark", title: "PR #482" },
] });
const diff = ui.diffView({
	path: "src/sessions/restore.ts", added: 3, removed: 1, lines: [
		["hunk", "@@ -18,5 +18,7 @@"],
		["ctx", "function restore(sessions: Session[]) {", 18, 18],
		["ctx", "  for (const session of sessions) {", 19, 19],
		["del", "    openSession(session, ⟦project.root⟧)", 20],
		["add", "    const dir = session.worktree", null, 20],
		["add", "    if (!existsSync(dir)) continue", null, 21],
		["add", "    openSession(session, ⟦dir⟧)", null, 22],
		["ctx", "  }", 21, 23],
		["ctx", "}", 22, 24],
	],
}) + ui.diffView({
	path: "tests/restore.test.ts", added: 6, removed: 0, lines: [
		["hunk", "@@ -34,0 +35,6 @@"],
		["add", 'it("skips missing worktrees", () => {', null, 35],
		["add", "  const [a, b] = createSessions(2)", null, 36],
		["add", "  removeWorktree(a.worktree)", null, 37],
		["add", "  restore([a, b])", null, 38],
		["add", "  expect(activeDir()).toBe(b.worktree)", null, 39],
		["add", "})", null, 40],
	],
});
const pr = `<div class="pr">
	<div class="verdict">${ui.icon("pull-request")} Ready to merge</div>
	<h3>Restore sessions in their original worktrees <span>#482</span></h3>
	<div class="branches"><code>main</code> ← <code>fix/restore</code> ${ui.metaDiff(9, 1)}</div>
	<h4>Checks</h4>
	${["Desktop build", "Session restore tests", "Type check"].map(name => `<div class="check">${ui.seal(16)}${name}</div>`).join("")}
	<h4>Review</h4>
	<div class="check">${ui.providerIcon("codex", 16)} Codex <span>Resolved</span></div>
	<p>What happens if a worktree has been deleted? Please cover that case before merging.</p>
	<div class="check">${ui.seal(16)} Approved after the regression test passed</div>
</div>`;
export const desktop = ui.appWindow({
	interactive: true, label: "Session restore demo",
	sidebar: ui.sidebar({ width: 290, projects: [{ name: "Zoes", rows }] }),
	main: strip + sessions.map(({ state, label, provider, items }, i) =>
		`<div class="session" ${i ? "hidden" : ""}>
			${ui.transcript(items)}
			<div class="dock">${ui.composer({ provider, model: ui.BRANDS[provider].short, state: state === "working" ? "working" : "idle" })}
			${ui.composerFooter({ branch: label === "Review" || label === "Fix" ? "fix/restore" : "restore/" + label.toLowerCase() })}</div>
		</div>`
	).join("") + `<div class="session review" hidden>${diff}</div><div class="session review" hidden>${pr}</div>`,
});
