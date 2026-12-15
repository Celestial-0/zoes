# Zoes bot: match the design

## UI changes at a glance

Only phases 4–7 change what the owner sees. Phases 1–3 are data and pocketd, and phase 8 is checks. Each desktop phase opens with a table of every change: what the app does now and what it will do. The tables mark each item **New** (the app has nothing like it now) or **Changed** (it exists but looks or works differently).

| Phase | New | Changed |
|---|---|---|
| 4 Sidebar, title, sheets | Pinned strip, screen icon and More unread pill, Stop all footer, welcome, Stop all confirm and success toasts | Needs you group, empty and error states, title (mood, click opens the panel, harness pill), first open and banner, row menu |
| 5 Messages | New messages pill, attaching images, image grid, outgoing hand-off line and brief | Reply line, hugging messages and owner Show more / Reply, reply pill, reactions on the bubble's corner, time labels and folded days, stops and failed card, made card, typing |
| 6 Cards | Ask card, waiting tray, merge-check card | Questions, worker rows, marks and change size |
| 7 Panel and sheets | Worker log in the panel | Activity groups, Library, new-bot steps, one settings sheet instead of tabs |

Some items **drop** something the app shows today that the design doesn't have: Up next, Computer and memory links in the panel; the Automations, Connectors, Memory and Abilities tabs; and model, effort and ticket settings. Nothing is removed until the owner answers question 3 below.

The design is `.ui-review/prototypes/zoes-bot/zoes-bot.html` (27 sections; open it at `http://127.0.0.1:8765/zoes-bot.html`). It is fixed: these plans change the code to match it, never the design. Build each section's description, its demo and its note.

Branch `zoes-bot-module` (draft PR #738). These plans follow on from `docs/plans/2026-12-10-zoes-bot-*.md` and keep its decisions and POC mode.

## Decisions (owner, 2026-12-13)

- Reactions and pinned messages are stored by pocketd, so every device sees them.
- Pinning a bot to the top is synced through pocketd, not kept in `desktop.json`.
- A bot works in many projects.
- Pinned messages show under the Library's All filter only, with no filter of their own.
- Everything else the design shows is built as shown, including the parts pocketd doesn't support yet: Mark as unread, the folders a bot keeps to, Always for this bot, red flags before merging, the Library, images in the chat, replies that jump back, and Stop all.

## Phases

| # | Plan | Needs | Size |
|---|---|---|---|
| 1 | [Data model: protocol and store](p1-data-model.md) (done) | — | M |
| 2 | [Chat backend](p2-chat-backend.md): reactions, pins, replies, images, stops, unread, Library, Stop all (done) | 1 | L |
| 3 | [Work backend](p3-work-backend.md) (done): worker steps, asks, Always for this bot, hand-offs, merge checks | 1 | L |
| 4 | [Desktop: sidebar, title and sheets around the chat](p4-desktop-shell.md) | 1 (some tasks none) | M |
| 5 | [Desktop: messages and composer](p5-desktop-messages.md) | 2 (some tasks none) | L |
| 6 | [Desktop: cards](p6-desktop-cards.md) | 3 (some tasks none) | L |
| 7 | [Desktop: bot panel, new bot and settings](p7-desktop-panel-and-sheets.md) | 1, 2, 3 | L |
| 8 | [Check against the design](p8-verify.md) | 4–7 | M |

Phases 2 and 3 can run side by side. Each desktop phase starts with the tasks that need no backend, so phases 4–6 can start before 2 and 3 land.

## Where each design section lands

| Section | Backend | Desktop |
|---|---|---|
| side | 1.2, 2.6, 2.8 | 4.1–4.4 |
| sidestates | — | 4.5 |
| title | — | 4.6 |
| first | 1.3 | 4.7 |
| composer | 2.3, 2.4 | 5.1–5.3 |
| bubbles | — | 5.4 |
| quote | 2.3, 2.4 | 5.5, 5.6 |
| react | 1.7, 2.1 | 5.7 |
| seps | — | 5.8 |
| system | 2.5, 3.9 | 5.9 |
| handoff | 3.6 | 5.10 |
| made | 1.3 | 5.11 |
| typing | — | 5.12 |
| allow | 3.3, 3.4 | 6.1 |
| tray | 3.3 | 6.2 |
| questions | — | 6.3 |
| workers | 3.1–3.3, 3.5 | 6.4 |
| marks | 3.1 | 6.5 |
| proof | 1.5, 3.7 | 6.6 |
| panel | 2.7 | 7.1, 7.2 |
| workerlog | 3.1, 3.3, 3.8 | 7.3 |
| newbot | 1.1, 1.4 | 7.4 |
| edit | 1.1–1.6 | 7.5 |
| welcome | — | 4.8 |
| menus | — | 4.9 |
| dialogs | 2.8 | 4.10 |

## Open questions for the owner

These are things the design doesn't settle. Each phase that needs an answer says so; nothing is decided for the owner.

1. The design's pinned strip holds three bots. What happens to a fourth pinned bot?
2. ~~Which Library filter lists pinned messages?~~ Decided: only All.
3. The Bots page now has Automations, Connectors, Memory and Abilities tabs, and the panel shows Up next, Computer and memory links. The design shows none of them. Should they be kept where they are, moved, or dropped?
4. ~~Should "Bring into the project" open a PR or apply changes to the project checkout?~~ Decided to open the PR composer for the worker's branch. The owner reviews it before publishing.
