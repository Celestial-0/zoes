# Zoes bot, phase 7: smaller additions and the big later items

Part of `2026-12-10-zoes-bot-module.md`. Each item is its own slice; pick them in this order unless the owner reorders.

## Small (S–M)

1. Main bot Zoe: seeded on first start, `BotInfo.main`, can't be deleted or moved into a folder.
2. `bot.duplicate`: copies soul, facts, approved skills and connectors; the copy's wakes start off.
3. `bot.memory.add` so the owner can add a fact; tidy-up off / nightly / weekly in `BotPatch`.
4. Chat search: a client message that returns message hits in a bot's home chats (the full-text index exists).
5. Reply-to id on `agent.prompt`, saved on the owner's message, with the quoted text added to the prompt.
6. Pinned messages: a table, pin / unpin, list in the Activity panel.
7. Reactions by the owner on any message (no bot reactions).
8. Per-bot notification settings and a daily run cap.

## Large (L each)

9. Event triggers (GitHub PR, Sentry, Linear, Slack) and a public webhook relay with key rotation.
10. Connectors as apps: sign-in flows, inbound asks, and "who can ask" enforced.
11. Suggestions from connected sources, with "Ask <bot>".
12. Import from OpenClaw / Hermes: soul, facts, skills, wakes (paused).

## Not doing (owner's calls, 2026-12-10)

Editing or deleting sent messages; group chats; numbers for unread; progress bars; bot 👀 reactions; issue cards; undo after deleting a bot.
