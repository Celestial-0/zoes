# Zoes bot, phase 6: a bot runs on the computer the owner picks

Part of `2026-12-10-zoes-bot-module.md`. Needs phases 2 and 5.

Today (dev): `decide.go` refuses "Bots run on this Mac only" for a bot or a delegation with an Environment.

## Steps

1. **Wire.** `BotInfo.host`, `BotPatch.host` (empty = this computer, else a linked host id). Goldens in Go, TS and Swift.
2. **Where the bot lives.** The bot store stays on the owner's pocketd (it is the source of truth). For a run on another host, send the run what it needs: preamble, rules, skills, the bot's folder (synced both ways after the run), MCP config and connector secrets for that run only.
3. **Runs on the host.** The home chat and the bot's workers start on that host through the existing host-to-host path (`docs/plans/2026-11-30-host-to-host-handoff.md`); lift the two refusals in `decide.go`.
4. **When the host is gone.** The bot shows "Couldn't reach <host>" with Retry and "Run here instead"; held work waits.
5. **Desktop.** The Settings computer picker lists This computer plus linked hosts with their state.

## Tests

- e2e with two pocketd instances: a bot set to the second host answers from it, its worker's worktree is on that host, its memory changes come back.
- A host that drops mid-run: the run fails visibly and nothing is lost from the bot's folder.

## Done when

The e2e passes and switching a bot between computers keeps its memory, skills and history.
