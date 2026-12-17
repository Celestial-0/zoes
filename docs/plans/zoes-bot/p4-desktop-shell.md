# Phase 4: desktop sidebar, title and sheets around the chat

## UI changes

New means the app has nothing like it now. Changed means it exists but looks or works differently.

| Task | | Now in the app | After (as in the design) |
|---|---|---|---|
| 4.1 | New | Only the main bot can be pinned | A strip of pinned bots under Zoe |
| 4.2 | Changed | An amber line on the row; the row stays in its folder | The row moves into a "Needs you" group above the folders, with an amber dot |
| 4.3 | New | — | A screen icon for a bot on another computer; a "More unread" pill |
| 4.4 | New | — | A footer with "N running" and Stop all |
| 4.5 | Changed | The empty list is plain text; there is no error state | An empty block with a mascot and New bot; an error with Try again |
| 4.6 | Changed | The title mascot stays idle; the name opens a pages menu; the harness is only in Settings | The mascot thinks during a turn; the name opens the bot panel; a harness pill beside Pause |
| 4.7 | Changed | "Say what X should work on"; chips sit above the composer; a plain banner | The bot's job and a short line, with chips inside the block; a red-tinted banner with ✕ and Sign in |
| 4.8 | New | — | A one-time welcome with the seven mascots hopping |
| 4.9 | Changed | The menu has Move to, Edit look, Pin, Pause and Delete | Open chat, Settings ⌘,, Pin to top, Mark as unread, Move to group, Stop ⌘., Delete; two-line items with a check on the current choice |
| 4.10 | New | Error toasts only | A Stop all confirm, and success toasts with a check icon |


Code lives in `packages/desktop/crates/pocket/src/bots/` (`list.rs`, `page.rs`, `status.rs`) and `bots.rs`. Follow ADR 0003: decisions in state methods or free functions, with a test beside them.

The tasks marked **(no backend)** can start now.

## Tasks

### 4.1 Pinned strip
- Under the main bot, show a compact strip of pinned bots (mascot and name) in pin order (`BotInfo.pinned`, 1.2).
- The menu's "Pin to top" works for every bot, not only the main one (`list.rs:371`).
- **Needs:** 1.2.
- **Design:** `side`.

### 4.2 Needs you
- A bot waiting on the owner moves into a "Needs you" group above the folders.
- The row gets an amber dot, and an amber line saying what for (`BotInfo.needs`, 2.9).
- **Needs:** 2.9. Until then it uses `bots/status.rs`.

### 4.3 Rows
- **(no backend)**
  - A small screen icon on a row whose bot runs on another computer (`BotInfo.host`).
  - The "More unread" pill when unread rows are scrolled out of view. Click scrolls to the next one.
- **Design:** `side`.

### 4.4 Stop all footer
- Show the footer "N running" with Stop all while anything runs (`BotInfo.running`, 2.9).
- Stop all opens the confirm in 4.10, then calls `bots.stop` (2.8).
- **Needs:** 2.8, 2.9.

### 4.5 Loading, empty, error
- **(no backend)**
- **Empty state:** the Zoes empty block with the mascot, "Only Zoe so far", "Make a bot for a job you keep doing by hand." and a New bot button (now plain text, `list.rs:447`).
- **Error state:** "Couldn't load your bots", "pocketd didn't answer." and Try again.
- **Design:** `sidestates`.

### 4.6 Title
- **(no backend)**
- The mascot in the title pill thinks while a turn runs. It now has `Mood::Idle` hard-coded (`page.rs:114`); use the mood already computed for the panel.
- Clicking the name opens the bot panel (it opens a pages menu now, `page.rs:116`).
- A harness pill on the right opens the harness menu (now only in Settings, `soul.rs:532`), next to Pause.
- **Design:** `title`.

### 4.7 First open and the banner
- **Empty chat:**
  - Show the bot large, its job (`BotInfo.job`, 1.3), and the line "Write below; it works in its own worktrees and reports back here."
  - The suggestion chips go inside the empty block (now above the composer, `composer.rs:33`).
- **Banner under the title:**
  - It uses the failed tint and an icon, and has ✕ to dismiss.
  - It covers a harness that is signed out on the bot's computer: "Claude Code is signed out on this Mac." with Sign in.
- **Needs:** 1.3 for the job; the rest is **(no backend)**.
- **Design:** `first`.

### 4.8 Welcome
- **(no backend)**
- Shown once, when only Zoe exists:
  - the seven mascots hop in turn on a flat fill;
  - "Meet the bots";
  - "Each one takes a job, works on its own, and tells you how it went.";
  - Not now / Make a bot.
- Add the hop to `ui/src/mascot.rs`, and turn it off for reduced motion.
- "Seen" is this desktop's view, so it is kept in `desktop.json`.
- **Design:** `welcome`.

### 4.9 Menus
- **(no backend)**
- The row menu, in order:
  - Open chat;
  - Settings ⌘,;
  - Pin to top;
  - Mark as unread (needs 2.6);
  - Move to group ›;
  - Stop what it's doing ⌘. (needs 2.8);
  - Delete….
- Right-click and ⋯ show the same menu.
- Add two-line menu items (title and a line under it) and a check on the current choice, for the New work and harness menus.
- **Design:** `menus` and `side`.

### 4.10 Dialogs and toasts
- **Stop all confirm:**
  - title "Stop every bot?";
  - text "Running workers stop and queued work is dropped. Chats and finished work stay.";
  - Cancel / Stop all.
- **Success toasts,** each with a check icon: "Stopped 2 workers", "Nothing to stop", "Saved to Scout's settings". Only error toasts exist now (`bots.rs:360`).
- **Design:** `dialogs`.

## Checks

- Unit tests for the grouping (Needs you, then pinned, then folders) and for the unread-pill target, as free functions.
- Capture steps for each state (phase 8).
