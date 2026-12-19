export type Category = "Guide" | "Comparison" | "Explanation" | "Engineering";

export type Post = {
	slug: string;
	title: string;
	category: Category;
	date: string;
	blurb: string;
	tags: string[];
	minutes: number;
};

const raw = import.meta.glob("./*.astro", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** Reading time from the post's own source: markup, frontmatter and JSON-LD stripped, 220 words a minute. */
const minutesOf = (slug: string) => {
	const body = (raw[`./${slug}.astro`] ?? "")
		.replace(/^---[\s\S]*?---/, "")
		.replace(/<script[\s\S]*?<\/script>/g, "")
		.replace(/<[^>]+>/g, " ")
		.replace(/&[a-z]+;/g, " ");
	return Math.max(1, Math.round(body.split(/\s+/).filter(Boolean).length / 220));
};

const posts: Omit<Post, "minutes">[] = [
	{
		slug: "switch-claude-code-to-codex-same-chat",
		title: "How to switch a chat from Claude Code to Codex without starting over",
		category: "Guide",
		date: "2026-12-16",
		blurb: "Move a Zoes chat from Claude Code to Codex in place. Zoes previews the context it will pass on, you edit or clear it, and nothing switches until you send.",
		tags: ["Claude Code", "Codex", "Sessions"],
	},
	{
		slug: "move-claude-code-session-to-remote-server",
		title: "How to move a Claude Code session to a remote server, conversation included",
		category: "Guide",
		date: "2026-11-23",
		blurb: "Move a running Claude Code or Codex session from your Mac to a server over SSH, with the branch, uncommitted files and the conversation, by hand or with Zoes.",
		tags: ["Claude Code", "SSH", "Remote"],
	},
	{
		slug: "vibe-kanban-alternative",
		title: "Vibe Kanban alternative: a local Board for coding agents",
		category: "Comparison",
		date: "2026-11-21",
		blurb: "Vibe Kanban is community maintained and runs locally. An MIT app whose Board starts each ticket in its own git worktree is Zoes. Free for individuals. Paid for teams.",
		tags: ["Board", "Worktrees"],
	},
	{
		slug: "clean-up-coding-agent-worktrees",
		title: "How to clean up the git worktrees your coding agents leave behind",
		category: "Guide",
		date: "2026-11-19",
		blurb: "Find, measure and remove the worktrees Claude Code, Codex and Cursor leave on disk, what each tool cleans up on its own, and how Zoes deletes them.",
		tags: ["Worktrees", "Git"],
	},
	{
		slug: "run-multiple-claude-code-agents-in-parallel",
		title: "How to run multiple Claude Code agents in parallel",
		category: "Guide",
		date: "2026-11-18",
		blurb: "Run Claude Code agents on one repo without collisions: one git worktree per agent, by hand or in Zoes, with status, diffs and sessions that keep running.",
		tags: ["Claude Code", "Worktrees", "Parallel agents"],
	},
	{
		slug: "conductor-alternative",
		title: "Open-source Conductor alternative: Zoes vs Conductor",
		category: "Comparison",
		date: "2026-11-18",
		blurb: "Zoes vs Conductor for parallel coding agents: license, price, platforms, supported agents, and what happens to local sessions when you close the app.",
		tags: ["Conductor", "Parallel agents"],
	},
	{
		slug: "t3-code-alternative",
		title: "T3 Code alternative: Zoes vs T3 Code",
		category: "Comparison",
		date: "2026-11-18",
		blurb: "Zoes vs T3 Code, two MIT apps for coding agents: platforms, agents, phone apps, what happens when you close the window, and when T3 Code fits better. Zoes is free for individuals and paid for teams.",
		tags: ["T3 Code", "Parallel agents"],
	},
	{
		slug: "crystal-alternative",
		title: "Crystal is now Nimbalyst: options for parallel Claude Code and Codex sessions",
		category: "Comparison",
		date: "2026-11-18",
		blurb: "Crystal was deprecated in February 2026 and replaced by Nimbalyst. Your options, including Zoes, an MIT app for parallel agents in git worktrees. Free for individuals. Paid for teams.",
		tags: ["Crystal", "Worktrees"],
	},
	{
		slug: "best-tools-run-multiple-coding-agents",
		title: "Best tools to run multiple coding agents in parallel on Mac (2026), compared fairly",
		category: "Comparison",
		date: "2026-11-18",
		blurb: "Eight desktop apps for running coding agents in parallel, compared: Zoes, Conductor, Paradev, Synara, Orca, Zeron, MonoCode and T3 Code.",
		tags: ["Roundup", "Parallel agents"],
	},
	{
		slug: "coding-agents-keep-running-after-closing-window",
		title: "Keep coding agents running after you close the window",
		category: "Explanation",
		date: "2026-11-18",
		blurb: "Why agents stop when a window closes, and how Zoes's daemon, pocketd, keeps Claude Code, Codex and other sessions and automations running.",
		tags: ["pocketd", "Sessions"],
	},
	{
		slug: "open-source-agent-workspace-no-paid-tier",
		title: "What free means across open-source agent workspaces",
		category: "Comparison",
		date: "2026-11-18",
		blurb: "What free means across agent workspaces like Paradev, Synara and T3 Code. Zoes is free for individuals and paid for teams.",
		tags: ["Pricing", "Open source"],
	},
	{
		slug: "native-mac-app-coding-agents-rust-gpui",
		title: "Native, not Electron: a Rust/GPUI app for your coding agents",
		category: "Engineering",
		date: "2026-11-18",
		blurb: "Why Zoes's desktop app is Rust on GPUI with a Go daemon and no Electron or Tauri, and how other native-minded agent apps compare.",
		tags: ["Rust", "GPUI", "pocketd"],
	},
	{
		slug: "run-multiple-codex-agents-git-worktrees",
		title: "Run multiple Codex CLI agents in git worktrees",
		category: "Guide",
		date: "2026-11-18",
		blurb: "Run several Codex CLI agents on one repository without collisions: one git worktree per agent, by hand or in Zoes, side by side with Claude Code.",
		tags: ["Codex", "Worktrees", "Parallel agents"],
	},
	{
		slug: "script-claude-code-codex-from-cli",
		title: "Script coding agents from your shell with zoes session wait",
		category: "Guide",
		date: "2026-11-18",
		blurb: "Start Claude Code or Codex in a new git worktree from a script, send a prompt, and branch on the exit code of zoes session wait. Copy-paste recipes.",
		tags: ["CLI", "Claude Code", "Codex"],
	},
];

export const POSTS: Post[] = posts.map((p) => ({ ...p, minutes: minutesOf(p.slug) }));

export const CATEGORIES: Category[] = ["Guide", "Comparison", "Explanation", "Engineering"];

export const postAt = (path: string) => POSTS.find((p) => path === `/blog/${p.slug}`);

export const formatDate = (iso: string, long = false) =>
	new Date(`${iso}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: long ? "long" : "short", year: "numeric", timeZone: "UTC" });

/** Same-tag posts first, then the nearest in date; the post itself never. */
export const related = (slug: string, count = 3) => {
	const me = POSTS.find((p) => p.slug === slug);
	if (!me) return [];
	const score = (p: Post) => p.tags.filter((t) => me.tags.includes(t)).length * 2 + (p.category === me.category ? 1 : 0);
	return POSTS.filter((p) => p.slug !== slug)
		.map((p, i) => ({ p, s: score(p), i }))
		.sort((a, b) => b.s - a.s || a.i - b.i)
		.slice(0, count)
		.map((x) => x.p);
};
