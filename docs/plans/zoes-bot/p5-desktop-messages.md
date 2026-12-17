# Phase 5: desktop messages and composer

## UI changes

| Task | | Now in the app | After (as in the design) |
|---|---|---|---|
| 5.1 | Changed | A filled bar reading "Replying to **who** · text"; placeholder "Message X" | A light line with a speech-bubble icon, the message “in quotes” on one line, and ✕; placeholder "Reply…" |
| 5.2 | New | — | A "N new messages" pill when you're scrolled up |
| 5.3 | New | "+" has mention, commands and automation | "+" can also attach images and files; paste and drop work |
| 5.4 | Changed | Every message has the same gap and corners; only bot messages fold; owner messages have only Copy | Back-to-back messages hug; long owner messages fold too; owner messages have Reply |
| 5.5 | Changed | A grey left-rule block, two lines, which does nothing when clicked | A thin outlined one-line pill tucked under the bubble; click jumps to the original and lights it |
| 5.6 | New | — | An image grid that opens in the lightbox |
| 5.7 | Changed | Reactions in a row under the bubble, lost on restart | Round badges pinned to the bubble's top corner, which pop in and are kept |
| 5.8 | Changed | A day label only; older history loads at the top | A time label after a long gap; older days fold behind "Show N earlier days" |
| 5.9 | Changed | Worker rows only open the log; a failed card has no buttons | Worker notes with Stop and Open log; a "Stopped" chip; a "X stopped this" line; a failed card with Try again and Switch harness |
| 5.10 | New | A centred line for an incoming hand-off | An outgoing "Handed to X · working · 4m" line that opens to the brief with Open and Stop; a brief card; reports show the other bot's face and name |
| 5.11 | Changed | Initials avatar; Create / Not now, then Open | The new bot's mascot, its job line, a "Made" tag, Open and Settings |
| 5.12 | Changed | A text caret | Dots, and a line with a spinner saying what it's doing |


Code lives in `packages/desktop/crates/pocket/src/bot_chat/` (`message.rs`, `composer.rs`, `logic.rs`, `cards.rs`, `proposal.rs`), `bot_chat.rs`, and the entry kinds in `crates/agents/src/bots/thread.rs`.

Keep the chat virtualized, and keep the 1200-item scroll baselines in CLAUDE.md.

## Tasks

### 5.1 Reply line in the composer
- **(no backend)**
- Replace the filled "Replying to…" bar (`composer.rs:85`) with the design's light line:
  - a speech-bubble icon;
  - the message in curly quotes, cut to one line;
  - ✕.
  - No fill.
- The placeholder becomes "Reply…" while a reply is set (it is always "Message {name}" now, `composer.rs:27`).
- **Design:** `composer`.

### 5.2 New messages pill
- **(no backend)**
- When the owner is scrolled up and new items arrive, show "N new messages" over the composer. Click jumps to the end.
- **Design:** `composer`.

### 5.3 Attach images and files
- Add an attach item to the "+" menu, and allow paste and drop. Files go through `bot.attachment.put`, then `agent.prompt` with `files` (2.4).
- **Needs:** 2.4.

### 5.4 Messages in a run
- **(no backend)**
- Back-to-back messages from the same side hug: tighter gap, and smaller corners between them.
- Long owner messages fold with Show more too (now only bot messages do, `message.rs:310`).
- Owner messages get Reply in their hover tools (now only Copy, `message.rs:139`).
- **Design:** `bubbles`.

### 5.5 Reply pill
- Above the owner's bubble, show the thin outlined one-line pill, tucked under the top of the bubble (now a grey two-line block, `message.rs:81`).
- Clicking it jumps to the original and lights it, using `bot_jump` and `lit` (`bot_chat.rs:306`), by `replyTo` (2.3). Its click does nothing now (`message.rs:93`).
- **Needs:** 2.3. The styling is **(no backend)**.
- **Design:** `quote`.

### 5.6 Images in the chat
- Show images from the owner and the bot in a grid that opens in the lightbox. Lay out sizes before the bytes arrive (2.4).
- **Needs:** 2.4.
- **Design:** `quote`.

### 5.7 Reactions
- Draw reactions as round badges pinned to the bubble's top corner: right for the bot's card, left for the owner's bubble. They pop in. They sit in a row under the bubble now.
- Read them from `bot.marks` and write them with `bot.react` (2.1). Drop the in-memory map (`bot_chat.rs:61`).
- Do the same for pins with `bot.pin` (`bot_chat.rs:63`).
- **Needs:** 2.1.
- **Design:** `react`.

### 5.8 Time and older days
- **(no backend)**
- Show a quiet time label ("Yesterday 6:40 PM") when the gap between messages is long.
- Fold older days behind "Show N earlier days", paging in through `bot.timeline` as now.
- **Design:** `seps`.

### 5.9 Worker notes and stops
- **Worker note:** reads like the bot's message, with "Stop <Name>'s worker" and "Open log" buttons (3.9).
- **Stopped:** the "Stopped" chip on a stopped turn, and the centred line "<Name> stopped this" (2.5).
- **Failed turn:** the card gets Try again (send the last owner message again) and Switch harness (opens the harness menu).
- **Needs:** 2.5 and 3.9. The failed card is **(no backend)**.
- **Design:** `system`.

### 5.10 Hand-offs and reports
- **Outgoing:** the line "Handed to Specs · working · 4m" opens in place to the brief, with Open Specs and Stop.
- **Incoming:** the brief card.
- **Report:** a report from another bot shows its face and name over the message.
- **Needs:** 3.6.
- **Design:** `handoff`.

### 5.11 A bot made a bot
- The created card uses the new bot's mascot (now initials, `proposal.rs:93`), its job line (1.3), a "Made" tag, and Open <Name> / Settings.
- **Needs:** 1.3.
- **Design:** `made`.

### 5.12 Typing
- **(no backend)**
- Dots while the bot thinks, and one line under them with a spinner saying what with ("Reading PR #809") from the agent's activity. Only a caret shows now (`message.rs:313`).
- **Design:** `typing`.

## Checks

- Unit tests:
  - the hug rule;
  - time-label gaps;
  - day folding;
  - badge side.
- Capture steps (phase 8).
- Re-measure the 1200-item scroll after 5.4 and 5.7.
