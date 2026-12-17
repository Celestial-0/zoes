# Zoes bot, phase 4: the chat gaps in pocketd

Part of `2026-12-10-zoes-bot-module.md`. Needs phase 1. Can run beside phase 3; each item ends with the desktop showing it. Sizes: S about a day, M a few days.

From the 2026-12-10 review of dev against the prototype.

1. **A bot's chat history belongs to the bot (M).** Today a bot's chat is one session; `new_chat`, a dead terminal or the 15-day cleanup splits or deletes it.
   - Add `bot_id` to `sessions` (orch migration); set it for home chats.
   - Keep a bot's home chats out of the 15-day cleanup.
   - `bot.timeline`: one read across all of a bot's home chats, oldest first, with a "New chat" break between them.
2. **Unread (M).**
   - A last-read item per bot for the owner in `pocketd.db`; `bot.read` sets it.
   - `BotInfo.unread` (bool, plus the first unread item id for the divider). Synced, so reading on the iPhone clears the desktop.
3. **Pause holds work (M).**
   - An owner's prompt to a paused bot is queued `held`; Wake releases held prompts in order.
   - A schedule that fires while paused is held once (not once per tick) and runs on wake; webhooks and Run now are held the same way.
   - Hand-offs to a paused bot stay refused (dev's rule).
4. **Stop also stops the workers (S).** `agent.interrupt` on a bot's home chat cancels the workers started during the interrupted turn (reuse `task_cancel`'s path). A worker not yet started never starts.
5. **Cards link to their data (S each).**
   - Worker and delegation results carry the PR (repo, number) when the worker opened one.
   - `schedule_task`'s tool result carries the automation id.
   - A `request_connector` tool: the bot asks for a connector, the chat shows a card, the owner adds it with `bot.connector.set`.
6. **Files (S + M).** `attach.put` takes any file type with a size limit. A `send_file` tool for bots, stored like the Board's comment files, plus a download message.
7. **Work items, first cut (S–M).** Show workers, runs and hand-offs from `bot.activity` as items with Now / Up next / Done; hand a live item to another bot.

## Wire

Every new field or message gets goldens in `pocketd/internal/proto/testdata/golden`, `protocol/test/golden.test.mjs` and the Swift kit. New timeline item kinds extend the closed list in `protocol/src/timeline.ts`.

## Done when

Each item has Go tests through pocketd's public messages, the goldens round-trip in all three languages, and the desktop shows it (divider, held label, Stop, PR card, file chip).
