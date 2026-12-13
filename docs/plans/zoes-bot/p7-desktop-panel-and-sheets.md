# Phase 7: desktop bot panel, new bot and settings

## UI changes

| Task | | Now in the app | After (as in the design) |
|---|---|---|---|
| 7.1 | Changed | Now, Up next, automations; done work under Library > History (8 lines) | Now, Automations, This week, Earlier with Show more, each line with its mark |
| 7.2 | Changed | Library lists pins, Memory, Abilities and History | Search, All / Images / Links / Files, a sort button, and rows of images, links and files from the chat |
| 7.3 | New | A worker opens its session elsewhere | The worker's log replaces the panel's home, with Back, steps, its ask, Stop worker and Bring into the project |
| 7.4 | Changed | One dialog with mascot, name, accessory, colour and Create | "Step 1 of 3": who is it (adds a job), then the computer and the projects / harness / New work / instructions steps only when there is a choice; Back / Continue |
| 7.5 | Changed | Full-page tabs (Automations, Connectors, Memory, Abilities, Settings) | One settings sheet with all the design's fields in order, Cancel / Save, and Delete |


Code lives in:
- `packages/desktop/crates/pocket/src/bots/panel.rs` and `bots/panel/`;
- `modals/new_bot.rs`;
- `bots/soul.rs` and `bots/soul/settings.rs`;
- `bots/tab.rs` and `bots/page.rs`.

## Tasks

### 7.1 Activity tab
- Groups in this order:
  - **Now:** running work.
  - **Automations:** each with its switch.
  - **This week.**
  - **Earlier,** with Show more.
- Each line has its mark (6.5) and age. It all comes from `bot.activity`, which already exists.
- Up next, Computer and memory links aren't in the design. **Blocked on** README question 3 for whether they stay.
- **Design:** `panel`.

### 7.2 Library tab
- Search, the All / Images / Links / Files segmented control, and the sort button ("Newest first" / "Oldest first").
- Rows are image thumbnails, links and files, from `bot.library` (2.7), paged as the list scrolls.
- Today the tab lists pins, Memory, Abilities and History. Where those go is README question 3.
- **Needs:** 2.7.
- **Design:** `panel`.

### 7.3 Worker log in the panel
- Opening a worker replaces the panel's home with its log, with Back. The chat keeps its place.
- The log shows:
  - a status tag and the PR link;
  - the read-only steps (3.1);
  - its ask card (6.1);
  - Stop worker (3.9);
  - Bring into the project (3.8) when there is a branch and no PR.
- **Needs:** 3.1, 3.3, 3.9, and 3.8 for its last button.
- **Design:** `workerlog`.

### 7.4 New bot
- **Step 1, "Who is it?":** mascot, colour, name and job. It is the only step when there is no choice to make.
- **Step 2:** the computer. It shows only with more than one computer.
- **Step 3:**
  - projects, picking several (1.1);
  - harness;
  - New work, "Asks before starting" by default (1.4);
  - Add instructions.
  - It shows only when there is a choice to make.
- "Step 1 of 3" in words, no progress bar. Back / Continue, and Create on the last step.
- **Needs:** 1.1, 1.3, 1.4.
- **Design:** `newbot`.

### 7.5 Settings sheet
- One sheet, opened from the panel's settings button and ⌘,. It replaces today's Settings tab (`bots/tab.rs`). Fields in the design's order:
  - look;
  - name;
  - job (1.3);
  - projects (1.1);
  - harness;
  - workers;
  - computer;
  - New work (1.4);
  - folders, "Edits outside these get flagged before merge." (1.5);
  - instructions (`SOUL.md` below the job);
  - Pin to top, "Shows in the strip under Zoe." (1.2);
  - "Runs without asking", with Remove on each rule (1.6);
  - Delete….
- Cancel / Save sends one `bot.update`.
- Model, effort, permissions and the ticket settings live in Settings today (`soul.rs:531`) but aren't in the design's sheet. They fall under README question 3.
- **Needs:** 1.1–1.6.
- **Design:** `edit`.

## Checks

- Unit tests:
  - which new-bot steps show, for each number of computers and projects;
  - the settings sheet's patch holds only the fields that changed.
- Capture steps (phase 8).
