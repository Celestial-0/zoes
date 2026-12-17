# Orca bots → Zoes bots

Sources: orca.dev/bots, orca.dev/docs/bots (quickstart, use-cases, connectors, import, security), and stablyai/orca `src/shared/bots/*`, `src/cli/specs/bot*.ts`.

"had" = already in the prototype before the Orca round; "added" = built in the Orca round. Pages open from the floating title menu, the panel, or ⌘2–6.

| Orca feature | Zoes prototype | Notes |
|---|---|---|
| Bot = name, picture, purpose, memory, automations, on one computer | had | |
| Create: name + picture → Create; purpose optional | had | Mascot + colour + name only, by user decision. Purpose, computer, agent live in Settings |
| Templates (24), Browse templates | skipped in create | User wanted a minimal sheet. First chat offers starter asks instead |
| First chat: greets, asks what to work on | added | Starter chips; bot writes its own purpose |
| Set up automations by asking in chat (schedule or event) | added | Automation card appears in chat, trigger added |
| Connect card when a job needs a connector | added | "Connect Slack" card in chat |
| Bot proposes another bot; nothing made until Create bot | added | Offer card → New bot sheet prefilled |
| Items: Needs you · In progress · Waiting (reason) · Planned · Done · Canceled, numbered | added | Feed the bot panel's Activity tab; no counts |
| Item detail: status, links (worker, PR checks/review, automation), events, comment | added | Item sheet |
| Reassign item to another bot (wakes it) or to you | added | Assignee in item sheet |
| Open PR keeps item open (Waiting on review) | added | |
| Close stale items after 3/5/7/14 days / never | added | Settings |
| Home panel beside chat | had | Full-height bot panel (GrokBot layout): Activity (Now, Automations, Suggested, Computer) and Library (Pinned, Memory, Abilities, History); empty sections hidden |
| Automations: hourly/daily/weekdays/weekly/cron/RRULE, pause/resume, run history | added | Automations page (title menu or panel), replaces Triggers + Runs |
| Webhooks: Copy URL, Rotate key, Delete hook, call list | added | |
| Connectors: Slack, GitHub, Linear, Discord, Google, Webhooks, Composio, MCP; "How to ask" line | added | Connectors page, per bot |
| @mention a bot in any chat | had | |
| Who can ask (default only you), Keep only me | added | Settings |
| Permission modes: Ask for approval / Accept edits / Approve for me / Full access | added | Settings |
| Notifications: needs permission, task complete, couldn't finish | added | Settings |
| Look around → Suggestions (read-only, every 4h weekdays) | added | All bots page + Suggested in the bot panel; per-bot toggle |
| Memory: soul.md + MEMORY.md, remember / forget | had | |
| Memory upkeep nightly / weekly / off, review + Undo | added | Memory page |
| Abilities (skills) + own tools (MCP by URL or command, sign in) | added | Abilities page |
| Workers in own worktree, step in (editor, terminal, browser, PR review) | had (toast) | Zoes Sessions does the step-in |
| Pause bot / pause automation | had | |
| Import from OpenClaw / Hermes / OpenBot: Comes over · Changes · Stays behind, automations arrive paused | added | Import sheet from New bot |
| Bot groups as shared rooms with threads | skipped | User: groups are sidebar folders, not conversations |
| Sidebar nests chats + workers under each bot | skipped | User asked for a flat, quiet sidebar |
| Status badges with counts ("1 needs you · 2 working") | skipped | User: no numbers, highlight only |
| Progress percentages | skipped | User: not trackable |
| Slack/GitHub/Linear threads as separate chats under the bot | partial | Source shown on each message; no extra sidebar rows |
| Enable bots, Keep computer awake (global) | skipped | App-wide settings, outside this module |
| Mobile app | skipped | Zoes iOS is separate |
