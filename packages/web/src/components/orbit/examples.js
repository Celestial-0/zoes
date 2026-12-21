import { delegatedPanel, fixture, machineMenu, automationCard, phone, phoneSessions } from "../../lib/ui.js";

export const delegated = delegatedPanel({ rows: [
	{ title: "Review open issues", provider: "opencode", phase: "done", elapsed: "0:52" },
	{ title: "Run restore tests", provider: "codex", phase: "working", elapsed: "1:12" },
	{ title: "Update release notes", provider: "cursor", phase: "working", elapsed: "0:38" },
] });

export const hosts = machineMenu({ machines: fixture.MACHINES, current: "devbox" });

export const automation = automationCard({
	name: "Release readiness", repo: "Zoes", provider: "codex", trigger: "Weekdays at 09:00", next: "Friday 09:00",
	folder: "~/code/zoes", missed: "",
	last: { status: "succeeded", when: "Today 09:00", note: "All checks passed. No new blockers.",
		strip: ["succeeded", "succeeded", "failed", "succeeded", "succeeded", "succeeded", "succeeded"] },
});

export const mobile = phone({ screen: phoneSessions({
	projects: ["Zoes"],
	upNext: [{ title: "Run the release build", provider: "codex", meta: ["Zoes", "release/build"], status: "needs", ask: "cargo build --release" }],
	working: [{ title: "Friday launch plan", provider: "claude", meta: ["Zoes", "release/plan"], status: "working" }],
}) });
