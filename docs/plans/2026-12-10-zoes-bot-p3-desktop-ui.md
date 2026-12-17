# Zoes bot, phase 3: the desktop Bots screen from the prototype

Part of `2026-12-10-zoes-bot-module.md`. Needs phases 1 and 2. Builds the prototype (`.ui-review/prototypes/zoes-bot/index.html`, `components.html`) on what pocketd already sends. Anything the backend doesn't have yet is left out or shown disabled, never faked.

## Starting point

Dev ships a Bots page in `crates/pocket/src/bots/` (`list`, `page`, `activity`, `memory`, `soul`, `wakes`, `inspector`, `status`) plus `modals/new_bot.rs`, all in one `BotScreens` field on `Desktop`. Rework it into the prototype's layout rather than starting over; drop what the prototype doesn't have (template gallery, New group with leads, Manage members).

Follow ADR 0003 (model logic in crates, one module per feature with its own state, thin `impl Desktop`) and the performance rules in CLAUDE.md (virtualized lists, nothing heavy in `render`).

## Slices, each shippable on its own

1. **Rail and sidebar.** Bots icon on the rail with one amber dot when a bot needs you. Sidebar: main bot pinned on top, then folders (fold, rename, delete keeps bots, drag a bot in or use Move to), two-line rows (mascot, name, last line or "Working · …"), unread as brighter bold text, no numbers. Fold state and order go in `desktop.json`.
2. **Mascots.** The Zoes mascot family from `zoe-bot.js`: seven accessories, twelve body colours (dark eyes on pale bodies), moods (idle, thinking, pointing, oops, asleep). Avatar string `mascot:<acc>:<body>`; read dev's `face:…` strings too.
3. **New bot / Edit look sheet.** Mascot, colour, name, live preview, Create disabled until named; from a folder's + it lands in that folder.
4. **Chat (GrokBot layout).** Floating title pill with the bot's menu, centred column, bot text in a bubble, your messages tinted with the bot's colour, hover actions (time, React later, Reply, Copy, Pin later, More), right-click menu. Streaming with the caret and Stop. Rich text: headings, lists, quotes, links, code blocks with Copy, tables, Show more past 14 lines. Images you attach (`attach.put`).
5. **Cards** from data pocketd has: worker status (`agent.delegations`), a worker's question with choices (answered with `permission.resolve`), failure with the reason, PR card from `gh.pr` on the worker's worktree, work log of tool steps, automation created (Turn on). Hand-off lines ("Zoe handed it to Specs") from timeline items with origin `handoff`.
6. **Activity panel.** Now, Up next, Pinned (later), Done, from `bot.activity`; rows jump to the chat or the tab; hidden below 1180 px, ⌥⌘0 toggles.
7. **Settings pages** opened from the title pill and the panel: Automations (on/off, run now, history), Connectors (generic MCP from dev), Memory (soul, facts, tidy-up), Abilities (skills), Settings (harness picker showing Claude only until phase 5, model, effort, permissions, who can work, computer picker showing This Mac only until phase 6, delete with confirm).
8. **Pause / Wake, Duplicate (later), Delete** in the bot menu.

## Left out until the backend lands

Unread position and divider (phase 4), held messages (phase 4), reactions and pins (phase 7), files a bot sends (phase 4), harnesses other than Claude (phase 5), other computers (phase 6), work items as their own list (phase 4).

## Verification

- Tests beside the logic, on plain value types (sidebar grouping and order, row line text, mascot string parsing, card choice from an item).
- Captures before and after with `.ui-review/fixture/capture.sh`, compared with the prototype screenshots at 1440×900 and 1100×700, dark and light.
- Performance: the bench capture with `FIXTURE_SESSIONS=60 FIXTURE_CHANGED=1200` keeps its baseline; a chat of 1200 items scrolls within the CLAUDE.md numbers.
- `/verify-anywhere` drives create, chat, hand-off, pause, delete end to end against a fake pocketd.

## Done when

Each slice passes the repo's checks and its captures match the prototype; the components page's conversation sections all have a real counterpart.
