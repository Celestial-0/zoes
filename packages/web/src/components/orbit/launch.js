import * as ui from "../../lib/ui.js";

export const sessions = [
	{
		label: "Plan", color: "#ffc889", title: "Friday launch plan", provider: "claude", state: "working",
		items: [
			{ kind: "user", text: "Get everything ready for Friday’s launch." },
			{ kind: "text", md: "I’ll check the build and pull the release notes together." },
			{ kind: "phase", title: "Reviewed the changes", steps: [
				{ verb: "Read", file: "CHANGELOG.md" }, { verb: "Read", file: "package.json" },
				{ verb: "Edited", file: "launch-plan.md", added: 32, removed: 0 },
			] },
			{ kind: "tasks", items: [
				{ label: "Review open issues", state: "done" }, { label: "Run the release build", state: "done" },
				{ label: "Write the launch plan", state: "active" },
			] },
		],
	},
	{
		label: "Research", color: "#a5d7ff", title: "Review open issues", provider: "opencode", state: "done",
		items: [
			{ kind: "user", text: "Check open issues for anything that could block Friday’s release." },
			{ kind: "text", md: "Two people reported losing sessions after a restart. Both were on the previous build." },
			{ kind: "phase", title: "Checked the issue tracker", steps: [
				{ code: "gh issue list --label bug" }, { code: "git log --oneline --grep=restore" },
			] },
			{ kind: "text", md: "**No open blockers.** The fix is on the release branch. I added a restart check to the launch plan." },
		],
	},
	{
		label: "Build", color: "#97edc9", title: "Run the release build", provider: "codex", state: "done",
		items: [
			{ kind: "user", text: "Run the release build and check that sessions survive a restart." },
			{ kind: "text", md: "The build passed. I reopened the app and all four sessions came back on their original branches." },
			{ kind: "phase", title: "Built the desktop app", steps: [
				{ code: "cargo test --release restore" }, { code: "cargo build --release" },
			] },
			{ kind: "tasks", items: [{ label: "Run restore tests", state: "done" }, { label: "Verify all four worktrees", state: "done" }] },
		],
	},
	{
		label: "Write", color: "#d3b5fc", title: "Update release notes", provider: "cursor", state: "working",
		items: [
			{ kind: "user", text: "Write the release notes from the merged pull requests." },
			{ kind: "text", md: "I’ll lead with the session restore fix and include a short example of running tasks in parallel." },
			{ kind: "phase", title: "Drafted the release notes", steps: [
				{ code: "gh pr list --state merged" }, { verb: "Edited", file: "CHANGELOG.md", added: 18, removed: 2 },
			] },
			{ kind: "tasks", items: [{ label: "Group changes by feature", state: "done" }, { label: "Check pull request links", state: "active" }] },
		],
	},
	{
		label: "Review", color: "#ffb6ce", title: "Review session restore", provider: "codex", state: "done",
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
	interactive: true, label: "Friday launch demo",
	sidebar: ui.sidebar({ width: 290, projects: [{ name: "Zoes", rows }] }),
	main: strip + sessions.map(({ state, label, provider, items }, i) =>
		`<div class="session" ${i ? "hidden" : ""}>
			${ui.transcript(items)}
			<div class="dock">${ui.composer({ provider, model: ui.BRANDS[provider].short, state: state === "working" ? "working" : "idle" })}
			${ui.composerFooter({ branch: label === "Review" ? "fix/restore" : "release/" + label.toLowerCase() })}</div>
		</div>`
	).join("") + `<div class="session review" hidden>${diff}</div><div class="session review" hidden>${pr}</div>`,
});
