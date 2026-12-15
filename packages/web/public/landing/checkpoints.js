// Demo: go back to before a message. Click a sent message, choose "Rewind chat and files" or "Rewind chat" and watch the chat and the changed files. Draws chat/transcript.rs, user_bubble.rs, meta.rs and git_ui/changes.rs through the kit.
import { button, changesPanel, composer, transcript } from "../ui/kit.js";
import { canvas, p, stage } from "./lib.js";

export const frames = [{ w: 820, h: 568 }];
const TURNS = [
	{ prompt: "Split the restore hook into two files", files: [["src/hooks/useRestore.ts", "M"], ["src/hooks/readSaved.ts", "A"], ["src/hooks/replay.ts", "A"]], added: 26, removed: 31, time: "10:04", worked: 52 },
	{ prompt: "Add a test for replay", files: [["src/hooks/replay.test.ts", "A"]], added: 18, removed: 0, time: "10:09", worked: 38 },
	{ prompt: "Rename readSaved to loadSaved", files: [["src/hooks/readSaved.ts", "M"], ["src/hooks/useRestore.ts", "M"]], added: 4, removed: 4, time: "10:14", worked: 21 },
];

export const init = () => ({ turns: TURNS.length, files: filesOf(TURNS.length), text: "", ask: null, note: "" });

const filesOf = (n) => {
	const seen = new Map();
	for (const t of TURNS.slice(0, n)) for (const [path, status] of t.files) if (!seen.has(path)) seen.set(path, status);
	return [...seen].map(([path, status]) => ({ path, status }));
};

const sheet = (s) => {
	const paths = new Set(TURNS.slice(s.ask, s.turns).flatMap((t) => t.files.map(([path]) => path)));
	const summary = paths.size === 1
		? `With files, ${[...paths][0]} goes back to how it was before this message.`
		: `With files, ${paths.size} files this chat changed go back to how they were before this message.`;
	return `<div class="l-scrim"><div class="z-ui z-pop z-sheet l-sheet" role="dialog" aria-modal="true" aria-labelledby="rewind-title" aria-describedby="rewind-body">
		<div class="l-sheet-body"><b id="rewind-title">Edit from here?</b>
			<div id="rewind-body"><p>The chat goes back to before this message, which comes back to the composer to edit and send again.</p>
			<p>${summary}</p><p>Files this chat didn't change are left as they are.</p></div>
		</div>
		<div class="l-sheet-actions">${button("Cancel")}${button("Rewind chat")}${button("Rewind chat and files", { variant: "primary" })}</div>
	</div></div>`;
};

export const view = (s) => ({
	chat: transcript(
		TURNS.slice(0, s.turns).flatMap((t) => [
			{ kind: "user", text: t.prompt, time: t.time },
			{ kind: "end", files: t.files.length, added: t.added, removed: t.removed, worked: t.worked, time: t.time },
		]),
		{ width: 440 },
	),
	input: composer({ text: s.text, caret: !!s.text, pills: false, width: 440 }),
	sheet: s.ask == null ? "" : sheet(s),
	panel: changesPanel({ branch: "refactor/restore-hook", turns: s.turns, changes: s.files, width: 300 }),
	note: s.note || "Choose a sent message to see what rewinding would change.",
});

export const html = (v) => [
	canvas(820, 568, `<div class="l-split"><div class="l-pane l-chatcol" style="width:520px"><div class="l-fill l-bottom">${p("chat", v.chat)}</div><div class="l-dock"><div>${p("input", v.input)}</div></div>${p("sheet", v.sheet, "l-over")}</div><div class="l-pane">${p("panel", v.panel)}</div></div>`, "l-card"),
];
export const controls = (v) => `<p class="l-note" data-part="note">${v.note}</p><div class="l-tools"><button type="button" class="s-btn s-btn-ghost s-btn-small l-reset">Start over</button></div>`;

export const mount = (root) => {
	const s = init();
	const ui = stage(root, {
		state: s,
		view,
		on: {
			".l-sheet .z-button": (i) => {
				const at = s.ask;
				if (i === 0) return void (s.ask = null);
				s.text = TURNS[at].prompt;
				s.turns = at;
				if (i === 2) {
					s.files = filesOf(at);
					s.note = "Rewound the chat and the files. The files this chat changed since are back as they were.";
				} else s.note = "Rewound the chat only. The files stay as they are.";
				s.ask = null;
				ui.say(s.note);
			},
			".z-prompt": [(i) => { s.ask = i; }, (i) => `Edit from here · ${TURNS[i].prompt}`],
			".l-reset": () => Object.assign(s, init()),
		},
	});
};
