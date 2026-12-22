import { delegatedPanel, fixture, machineMenu, automationCard, phone, phoneSessions } from "../../lib/ui.js";

export const delegated = delegatedPanel({ rows: [
	{ title: "Trace the folder mix-up", provider: "opencode", phase: "done", elapsed: "0:52" },
	{ title: "Restore each worktree", provider: "codex", phase: "working", elapsed: "1:12" },
	{ title: "Test a missing worktree", provider: "cursor", phase: "working", elapsed: "0:38" },
] });

export const hosts = machineMenu({ machines: fixture.MACHINES, current: "devbox" });

export const automation = automationCard({
	name: "Session restore tests", repo: "Zoes", provider: "codex", trigger: "Weekdays at 09:00", next: "Tomorrow 09:00",
	folder: "~/code/zoes", missed: "",
	last: { status: "succeeded", when: "Today 09:00", note: "All four chats reopened in their own worktrees.",
		strip: ["succeeded", "succeeded", "failed", "succeeded", "succeeded", "succeeded", "succeeded"] },
});

export const mobile = phone({ screen: phoneSessions({
	projects: ["Zoes"],
	upNext: [{ title: "Restore each worktree", provider: "codex", meta: ["Zoes", "fix/restore"], status: "needs", ask: "pnpm test restore" }],
	working: [{ title: "Fix session restore", provider: "claude", meta: ["Zoes", "restore/plan"], status: "working" }],
}) });
