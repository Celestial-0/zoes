# Zoes Design M6: end-to-end proof

Branch `wip/zoes-design-m6`. Screens are 1440 px wide. Each `<run>/` holds its screenshots, `steps.txt` and `pocketd-frames.jsonl` (what the desktop sent the fixture). Run scripts sit beside this file; `drive-env.sh` wraps `drive.sh` with the design fixture. The editor runs (`j3-editor`, `j3-edit*`, `j3-edit-input`, `j3-pointer`, `j3-review`, `j3-export`) ran on the final build. `j1-library`, `j2-folders` and `j3-card` ran before the three fixes, which touch only the editor pane.

## Library (fixture)

- `j1-library/rail.png`: the rail pencil opens the library: 6 designs, 3 folders and Unfiled.
- `j1-library/palette.png`: `⌘K` then `>Design` opens the same library.
- `j1-library/folder.png`: Editorial folder filter: 2 designs, breadcrumb "All designs › Editorial".
- `j1-library/filter-open.png`: Filter popover lists projects with counts (home 2, research 2, zoes 2).
- `j1-library/project-chip.png`: zoes chip + Editorial: Kyoto only; folder counts follow the chip.
- `j1-library/search.png`: `/` focuses search; "kyoto" leaves 1 design.
- `j1-library/sort-menu.png`: sort menu: Recent activity, Name, Project.
- `j1-library/sort-name.png`: sorted by Name (Color studies … Wave Radio).
- `j1-library/sort-project.png`: sorted by Project (home, home, research, research, zoes, zoes).
- `j2-folders/new-typed.png`, `created.png`: New folder dialog with "Summer", then created. Frame `design.folder.create` design-14, expectedCatalogVersion 21.
- `j2-folders/select-two.png`, `move-menu.png`, `moved.png`: Select Kyoto and Wave, Move to… Summer. Frame `design.move` design-20 (ids …0001, …0006), expectedCatalogVersion 22.
- `j2-folders/rename-typed.png`, `renamed.png`: rename to "Summer 2027". Frame `design.folder.rename` design-25, version 23.
- `j2-folders/delete-open.png`, `delete-cancelled.png`: delete dialog, Cancel sends no frame.
- `j2-folders/deleted.png`, `unfiled.png`: confirm sends `design.folder.delete` design-31, version 24; both designs are back in Unfiled and the notice says so.

## Open a design, edit, agent

- `j3-card/card-before.png`, `card-saved.png`, `card-open.png`: chat page card "Save to Designs" sends `design.import` design-7 (agentId parser, callId tu-t2), the card turns to "Open in Design", the pane opens beside the chat.
- `j3-editor/opened.png`: the design beside its chat, "zoes · revision 1".
- `j3-editor/device-768.png`: 768 click now switches to Tablet · 768 × 1024 (was ignored: `before-fix/device-768-click-ignored.png`).
- `j3-editor/device-390.png`: 390 click switches to Phone · 390 × 844.
- `j3-editor/source.png`: `<>` shows the real document source.
- `j3-edit-picked/picked.png`: picked headline: composer chip "1 Design / Kyoto travel guide", edit bar `<h1> Kyoto travel guide`. The pick is the named step `design-pick` (a click inside the native web view doesn't reach it).
- `j3-edit-input/typed.png`, `applied.png`: field prefilled and focused after the pick, a real click in the field, ⌘A, type "Kyoto, slowly", click Apply: `design.save` design-17, expectedContentRev 1, then "revision 2".
- `j3-edit-saved/edit-saved.png`: same edit by the named step `design-edit`, "Kyoto, slowly", revision 2 (`design.save` design-15, rev 1).
- `j3-edit-undone/undone.png`: header Undo click: original headline, revision 3 (`design.save` design-18, expectedContentRev 2).
- `j3-edit-redone/redone.png`: header Redo click: "Kyoto, slowly", revision 4 (`design.save` design-21, expectedContentRev 3).
- `j3-pointer/pointer.png`: opening binds the chat (`design.bind` design-11); the fixture's `design.activity` draws the pointer outline on `#headline` and "Claude Code is looking at…" in the header.
- `j3-review/review.png`, `pocketd-frames.jsonl`: the fixture's `design.review` is answered with `design.reviewResult` r1, status ok, rev 1, captures for desktop and phone with the target boxes (`#headline` 1 match, `.nothing` 0, `a` 3).
- `j3-export/export.png`: the Export arrow is pressed. It opens the native save panel, which an unattended run can't answer: **file not verified**.

## Bugs found by the walkthrough (fixed)

- `before-fix/device-768-click-ignored.png`: 768 (and 1280, and Select/Preview) clicks did nothing: the mode, device and edit-action rows all gave their segments the id `("segment", i)`, so clicks collided. Each row now has its own parent id.
- `before-fix/pick-field-empty.png`, `apply-empty-field-refused.png`: after a pick the value field was empty and unfocused ("Type the new text."). `picked` now stages the action so the field is prefilled and focused.
- `before-fix/field-click-then-typing-ignored.png`, `field-click-then-typing-ignored-crop.png`: a click in the field gave focus to it and the editor's root press handler took it straight back; typing went nowhere ("That is what it already is"). The field's wrapper now stops that press.

## Real daemon (isolated pocketd)

`../e2e/` holds `daemon.sh` (builds pocketd and the fake claude, seeds an isolated HOME and POCKET_HOME, own socket, `POCKETD_SOCK` unset), `lib.ts` and `walk.ts` (`bun walk.ts a|b <base> <out>`, over the daemon's unix-socket websocket). Outputs are in `../e2e/out/`: `walk-a-results.jsonl` 39 of 39 ok, `walk-b-results.jsonl` 4 of 4 ok after a daemon restart, plus the frames both ways.

- `real-daemon/sign-in-blocks.png`: the capture-mode desktop pointed at that daemon (`HOME` scratch, `POCKET_HOME` the daemon's) stops at "Sign in to Zoes". Getting past it means a click on "Continue without an account"; I did not retry that after the run was declined, so the library on the real daemon is **not captured**. The daemon side is proved over its websocket.
