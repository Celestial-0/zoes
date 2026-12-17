# Phase 6: desktop cards

## UI changes

| Task | | Now in the app | After (as in the design) |
|---|---|---|---|
| 6.1 | New | Asks show only as the sidebar's Needs you line | An ask card in the chat: the command, Allow, Always for X, Deny, "1 of N", and an answered state |
| 6.2 | New | — | A waiting tray above the composer when two or more workers wait |
| 6.3 | Changed | Small buttons, the first one primary | Number chips with keys 1–9, checkboxes and Done, Question 1 of 3 with Back / Next, ✕ to skip, "Or just type", and an answered state |
| 6.4 | Changed | Queued shows "Starting"; a waiting row shows only the question; there are no done steps; a click opens another session | "Waits for a free slot"; the ask inside the row; the done row has steps, a summary and "Step 5 of 5"; a click opens the log in the panel |
| 6.5 | Changed | Ad-hoc icons and a plain check | Five marks (seal check, cross, ring with a dot, empty ring, attention) and a coloured "+120 −30 · 4 files" |
| 6.6 | New | Only an "Open PR" button | A merge-check card with checks, up to date, flags, Refresh, Merge anyway, a confirm, a skeleton and an error |


Code lives in `packages/desktop/crates/pocket/src/bot_chat/cards.rs` and the entry kinds in `crates/agents/src/bots/thread.rs`. Marks are shared with the panel, so they go in `ui`.

## Tasks

### 6.1 Ask card
- Render the bot's asks in the chat. Today `agents.pending` only feeds the "Needs you" line.
- The card shows:
  - the exact command, with Allow, "Always for <Name>" and Deny;
  - "1 of N" when several are waiting.
- Once answered, it keeps the command and says what was chosen ("Allowed once", "Denied").
- Always sends `bot-always` and toasts "Saved to <Name>'s settings" (3.4).
- **Needs:** 3.3, 3.4.
- **Design:** `allow`.

### 6.2 Waiting tray
- When two or more workers wait, show their rows above the composer. Show scrolls to that ask.
- With only one waiting, the card in the chat is enough.
- **Needs:** 3.3.
- **Design:** `tray`.

### 6.3 Questions
- **(no backend)**
- Options get number chips, and pressing 1–9 answers. Two plain options are just two buttons.
- A pick-several question has checkboxes and Done.
- Several questions page with "Question 1 of 3", Back and Next.
- The card also has ✕ to skip, "Or just type your answer.", and an answered state that shows the pick.
- Today it has small buttons only (`cards.rs:174`).
- **Design:** `questions`.

### 6.4 Worker rows
- **Queued:** "waits for a free slot" (3.2). It says "Starting" now.
- **Working:** the live step (already done, `cards.rs:95`).
- **Waiting:** the ask inside the row, with command, Allow, Always and Deny (3.3).
- **Done:**
  - "N earlier steps", the last steps, and the summary (3.1);
  - footer "Step 5 of 5" and Open log.
- Clicking a row opens its log in the panel (7.3). It now opens the worker's session elsewhere.
- **Needs:** 3.1–3.3.
- **Design:** `workers`.

### 6.5 Marks and change size
- Five marks:
  - **done:** the app's seal check (`ui.rs:154`, badge plus check-seal);
  - **failed:** red cross;
  - **now:** ring with a dot;
  - **next:** empty ring;
  - **look:** amber attention.
- Use them in step lists, the panel's activity, and the merge-check card.
- Diff size as "+120 −30 · 4 files" in mono, coloured.
- **(no backend)** for the marks. Diff size needs 3.1.
- **Design:** `marks`.

### 6.6 Merge-check card
- Calls `bot.proof` (3.7). The card shows:
  - repo, number and title, with Open;
  - branch → base and size;
  - "Checks pass on the last commit";
  - "Up to date with main";
  - each flag ("Skips …", "Edits apps/api, outside Scout's folders");
  - Refresh, and Merge (Merge anyway when there are flags).
- It has a skeleton while loading, and "Couldn't check #809" with Refresh on error.
- Merge opens "Merge #809 into main?" ("This merges on GitHub and can't be undone from Zoes.") with Cancel / Merge.
- **Needs:** 3.7.
- **Design:** `proof`.

## Checks

- Unit tests:
  - question paging and keys;
  - which worker state shows which parts;
  - the merge button's label from the flags.
- Capture steps (phase 8).
