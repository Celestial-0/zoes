# Phase 2: chat backend

> **UI changes: none.** This phase is pocketd only. It unlocks:
> - reactions and pins that persist (5.7);
> - the reply pill's jump (5.5);
> - images (5.3, 5.6);
> - Stopped (5.9);
> - Mark as unread (4.9);
> - the Library (7.2);
> - Stop all (4.4, 4.10);
> - the Needs you line (4.2).

Make pocketd do what the chat in the design needs. All verbs are owner-only and gated on `bots.v2`, as the current bot verbs are (`wsserver/botverbs.go`, `wsserver/bottimeline.go`).

## Tasks

### 2.1 React and pin a message
- `bot.react {id, botId, agentId, itemId, emoji}` toggles the owner's reaction. Only the six emoji are accepted (1.7).
- `bot.pin {id, botId, agentId, itemId, pinned}` pins a message or takes the pin off.
- After each change, push `bot.marks` to every connection that offers `bots.v2`.
- **Done when:** a react sent from one connection reaches a second connection, and survives a pocketd restart.
- **Design:** `react`, and "Pin to Library" in the bot message's hover tools.

### 2.2 Library contents for pinned messages
- Pins come back in `bot.library` (2.7) as kind `pin`.
- **Blocked on** README question 2: which filter shows them.

### 2.3 Replies that know what they answer
- `agent.prompt` takes an optional `replyTo {agentId, itemId}` when the target is a bot's Home chat.
- pocketd checks that the item is in one of that bot's chats, and stores the link with a one-line snippet (1.8).
- The harness still gets the quote as `> …` lines above the text, so the model sees it. The timeline item carries `replyTo` (1.8), so the desktop stops parsing `> ` (`bot_chat/message.rs` `quoted`).
- **Done when:** `bot.timeline` returns `replyTo` on the owner's item, and a reply to a message in an older Home chat still resolves.
- **Design:** `composer` (reply line) and `quote` (pill that jumps back).

### 2.4 Images and files from the owner
- `bot.attachment.put {id, botId, name, data}` (base64, with the same size cap the main chat uses) stores the file in the bot's folder on the computer the bot runs on, and answers with `fileId`.
- `agent.prompt` takes `files: [fileId]`. pocketd passes the paths to the harness the way it already does for its own file cards.
- Read back through `bot.attachment`, which already exists.
- The owner's timeline item lists its files with `{fileId, name, kind: image|file, width?, height?}`, so the desktop can lay out the grid before the bytes arrive.
- **Done when:** an image sent to a bot on a linked host is readable by that bot, and shows on a second desktop.
- **Design:** `quote` (image grid and lightbox) and the composer's "+".

### 2.5 Stopped turns
- When a turn of a bot's Home chat is interrupted, mark the turn's last item with `stopped: {by: "owner" | "<botId>"}`.
- If another bot stopped it, add a control item "<Name> stopped this".
- **Design:** `system` (the "Stopped" chip and the centred line "Echo stopped this").

### 2.6 Mark as unread
- `bot.read {unread: true}` (1.9) sets the mark just before the bot's latest message. `BotInfo.unread` turns on, and the sidebar dot comes back.
- **Design:** "Mark as unread" in the `side` menu.

### 2.7 Library
- `bot.library {id, botId, filter: all|images|links|files, query?, order: newest|oldest, before?}`. It answers with a page of `{kind, title, url?, fileId?, at, agentId, itemId}` plus `hasMore`.
- pocketd fills a `bot_library` index as items are written: links from the bot's and the owner's text, file cards, and owner attachments (2.4).
- On first run, fill it once from existing history.
- **Done when:** a search for a link in a chat with 5,000 items answers in under 50ms.
- **Design:** `panel`, Library tab (search, All / Images / Links / Files, Newest first / Oldest first).

### 2.8 Stop a bot, and Stop all
- `bot.stop {id, botId}` interrupts the bot's running turn, stops its running workers, and cancels its queued ones.
- `bots.stop {id}` does the same for every bot.
- Both answer with `{turns, workers, queued}`, so the desktop can toast "Stopped 2 workers".
- **Design:** `side` (Stop all footer; "Stop what it's doing ⌘." in the menu) and `dialogs` (confirm, then toast).

### 2.9 What the sidebar needs about running work
- `BotInfo.running: number` counts the bot's running turn and workers, for the footer's "N running" and for when Stop all shows.
- `BotInfo.needs: string?` is the line saying what the bot waits on (an ask, a question, a merge). It replaces the desktop's own guess (`bots/status.rs`), so a bot on a linked host shows it too.
- **Design:** `side` ("Needs you" with its amber line, and the footer).

## Checks

- Add golden files for each new verb and message.
- Add a wsserver test for each verb's refusal when the item or bot is unknown.
- Add one e2e test: react, then restart, then react again.
