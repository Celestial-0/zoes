// From crates/pocket/src/git_ui/changes.rs, git_ui/changes/{header,scope,commit_box,rows,feed}.rs, git_ui/diff.rs, git_ui/diff/row.rs and crates/theme/src/theme.rs (material_icon, file_icon).
import { cls, esc, icon } from "./base.js";
import { metaDiff } from "./status.js";
import { EXTENSIONS, FILE_ICONS, NAMES } from "./file-icons.js";

/** theme.rs `material_icon`: the whole name, then its extension; folders are folder / folder-open. */
export const fileIcon = (path, size = 16, { folder = false, open = false } = {}) => {
	const name = path.split("/").pop().toLowerCase();
	const id = folder ? (open ? "folder-open" : "folder") : NAMES[name] ?? EXTENSIONS[name.split(".").pop()] ?? "file";
	return `<span class="z-icon z-file-icon" style="--s:${size}px" aria-hidden="true">${FILE_ICONS[id]}</span>`;
};

/** `ui::git_color`: A in SUCCESS_TEXT, D in FAILED_TEXT, anything else WAITING. */
const gitColor = (s) => (s === "A" ? "var(--z-success-text)" : s === "D" ? "var(--z-failed-text)" : "var(--z-waiting)");

/** rows.rs file row: h 28, radius 7; icon 16, name 13 TEXT, last folder 12 TEXT_4, then its git letter (mono 11 semibold). */
const fileRow = ({ path, status = "M", selected }) => {
	const parts = path.split("/");
	const name = parts.pop();
	return `<div class="${cls("z-file", selected && "z-on")}">${fileIcon(name)}<span class="${cls("z-file-name", status === "D" && "z-gone")}">${esc(name)}</span><span class="z-file-dir z-truncate">${esc(parts.pop() ?? "")}</span><span class="z-git" style="color:${gitColor(status)}">${status}</span></div>`;
};

/** rows.rs section: disclosure, a 12px SEMIBOLD TEXT_2 label ("Staged Changes", "Changes"), its count pill. */
const section = (label, files) =>
	files.length ? `<div class="z-section">${icon("chevron-down", 12, "text-2")}<span class="z-grow">${label}</span><span class="z-count-pill">${files.length}</span></div>${files.map(fileRow).join("")}` : "";

/**
 * The Changes panel: branch header, the Uncommitted / Turns / Branch switch, the commit box ("Message (⌘↩ to commit)", Commit) and the file list.
 * Files are `{ path, status: "M" | "A" | "D", selected }`.
 * @example changesPanel({ branch: "fix/restore-handoff", changes: [{ path: "src/restore.ts", status: "M", selected: true }] })
 */
export const changesPanel = ({ branch = "main", turns = 3, staged = [], changes = [], message = "", width = 320 } = {}) =>
	`<div class="z-ui z-changes" style="--pw:${width}px"><div class="z-changes-head">${icon("branch", 13, "text-3")}<span class="z-mono z-grow z-truncate">${esc(branch)}</span><span class="z-head-button">${icon("list-flat", 15, "text-2")}</span><span class="z-head-button">${icon("more", 15, "text-2")}</span></div><div class="z-scope"><span class="z-switch"><span class="z-seg z-on">Uncommitted</span><span class="z-seg">Turns <span class="z-seg-n">${turns}</span></span><span class="z-seg">Branch</span></span></div><div class="z-commit"><div class="z-commit-field"><span class="z-grow ${message ? "" : "z-placeholder"}">${esc(message || "Message (⌘↩ to commit)")}</span><span class="z-write">${icon("sparkle", 14, "text-3")}</span></div><div class="${cls("z-split", message && "z-ready")}"><span class="z-split-main">${icon("check", 14)}${staged.length ? "Commit" : "Commit All"}</span><i></i><span class="z-split-more">${icon("chevron-down", 13)}</span></div></div><div class="z-files">${section("Staged Changes", staged)}${section("Changes", changes)}</div></div>`;

/** diff.rs line kinds: hunk, add, del, or context (" "). */
const SIGN = { add: "+", del: "-", ctx: "" };

/**
 * diff.rs unified rows: two 34px number columns in TEXT_5, the sign, then the code (code font 12, line 20).
 * `lines` are `[kind, text, oldNo?, newNo?]` with kind hunk, add, del or ctx; `words` marks changed words in a line with ⟦…⟧.
 * @example diffView({ path: "src/restore.ts", added: 12, removed: 3, lines: [["hunk", "@@ -40,7 +40,9 @@ export function restore"], ["del", "  reveal(term)", 42], ["add", "  if (term.ready) reveal(term)", null, 42]] })
 */
export const diffView = ({ path = "", added, removed, lines = [], head = true } = {}) => {
	const words = (t, kind) => esc(t).replace(/⟦(.*?)⟧/g, `<mark class="z-word-${kind}">$1</mark>`);
	const rows = lines
		.map(([kind, text, a = "", b = ""]) =>
			kind === "hunk"
				? `<div class="z-hunk">${icon("unfold", 11, "text-4")}<span>${esc(text)}</span></div>`
				: `<div class="z-line z-l-${kind}"><span class="z-ln">${a ?? ""}</span><span class="z-ln">${b ?? ""}</span><span class="z-sign">${SIGN[kind]}</span><span class="z-code">${words(text, kind)}</span></div>`,
		)
		.join("");
	const bar = head
		? `<div class="z-diff-head">${fileIcon(path, 16)}<span class="z-truncate"><span class="z-diff-dir">${esc(path.split("/").slice(0, -1).join("/"))}${path.includes("/") ? "/" : ""}</span>${esc(path.split("/").pop())}</span>${added != null ? metaDiff(added, removed, 11.5) : ""}<span class="z-grow"></span><span class="z-segmented"><span class="z-on">Unified</span><span>Split</span></span></div>`
		: "";
	return `<div class="z-ui z-diff">${bar}<div class="z-diff-body">${rows}</div></div>`;
};
