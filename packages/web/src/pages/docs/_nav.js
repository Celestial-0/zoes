// The docs' table of contents, in reading order. The sidebar, the prev/next links and the search index all come from it.
export const NAV = [
	{ group: "Get started", pages: [
		{ href: "/docs/", title: "Run your first agent" },
		{ href: "/docs/install", title: "Install Zoes" },
	] },
	{ group: "Use Zoes", pages: [
		{ href: "/docs/sessions", title: "Sessions and status" },
		{ href: "/docs/worktrees", title: "Work in worktrees" },
		{ href: "/docs/review", title: "Review and commit changes" },
		{ href: "/docs/checkpoints", title: "Go back to before a message" },
		{ href: "/docs/board", title: "Plan work on the Board" },
		{ href: "/docs/automations", title: "Schedule automations" },
		{ href: "/docs/delegation", title: "Delegate work from a chat" },
		{ href: "/docs/hosts", title: "Run agents on another machine" },
		{ href: "/docs/iphone", title: "Pair an iPhone" },
	] },
	{ group: "Reference", pages: [
		{ href: "/docs/agents", title: "Supported agents" },
		{ href: "/docs/cli", title: "The zoes command" },
	] },
	{ group: "Explanation", pages: [
		{ href: "/docs/architecture", title: "How Zoes runs" },
	] },
];

export const PAGES = NAV.flatMap(({ group, pages }) => pages.map((p) => ({ ...p, group })));

export const sourceOf = (href) => `packages/web/src/pages/docs/${href === "/docs/" ? "index" : href.slice("/docs/".length)}.astro`;
