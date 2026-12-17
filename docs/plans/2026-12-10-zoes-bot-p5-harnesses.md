# Zoes bot, phase 5: bots on any harness

Part of `2026-12-10-zoes-bot-module.md`. Needs phase 2. Carries out ADR 0009 (`docs/adr/0009-bots-run-on-the-harness-the-owner-picks.md`).

## What ties bots to Claude on dev

- `internal/launch/claude.go:168` `runFlags`: `--plugin-dir`, `--append-system-prompt-file`, `--add-dir` carry the rules, tools, skills and the bot's folder.
- `internal/launch/claude.go` `bot()`: refuses a bot on any provider but Claude.
- `internal/orch/decide.go:907`: "A bot and its workers run on claude".
- `internal/orchhost/orchhost.go:754`: `--strict-mcp-config` keeps bot runs off this Mac's MCP servers.

## Harness support

| Harness | ACP | Bot instructions | Extra folders | MCP isolation | Skills | Guard | Resume |
|---|---|---|---|---|---|---|---|
| Claude Code | No | `--append-system-prompt-file` | `--add-dir` | `--strict-mcp-config` | Plugin | Hook | `--resume` |
| Codex | No | Developer instructions | Writable roots | Disable other servers | Skills root | Ask | `thread/resume` |
| Cursor | Yes | `AGENTS.md` | By capability | Private home | None | Ask | ACP load |
| Grok | Yes | `AGENTS.md` | By capability | Private home | None | Ask | ACP load |
| OpenCode | Yes | `AGENTS.md` | By capability | Private home | None | Ask | ACP load |
| fx | Yes | `AGENTS.md` | By capability | Private home | None | Ask | ACP load |
| Hermes Agent | Yes | `AGENTS.md` | By capability | Private home | None | Ask | ACP load |
| Antigravity | Yes | `_meta.antigravity.systemPrompt.append` when advertised | By capability | Private home | None | Ask | ACP load |
| Pi and Omp | No | No bot adapter for Pi RPC | | | | | |

On ACP, pocketd sends the bot and group folders when the agent advertises `additionalDirectories`. It prefers the [ACP session capabilities](https://agentclientprotocol.github.io/typescript-sdk/types/SessionCapabilities.html) for `systemPrompt`, then Antigravity's append extension. Otherwise it writes `AGENTS.md` in the private home of the run and opens the session there. OpenCode reads [global instructions](https://opencode.ai/docs/instructions) from that home with project config disabled, so its session can start in the bot folder or the worktree. The agent must read that file to receive the preamble.

The process uses a private home for the run, so a login stored in the owner's home may need an API key instead. Each new or loaded session gets the bot's stdio connectors. HTTP and SSE require the corresponding MCP capability. The `zoes` server uses HTTP. A failed `session/load` falls back to `session/resume`.

## Steps

1. **Spike, one day, no code kept.** For each of Claude Code, Codex, Cursor, OpenCode, Hermes Agent, Antigravity and Pi (`internal/providers/`), write down: how to add a system prompt, extra folders, an MCP config that replaces the user's, a skills folder, a pre-tool hook, and resume. Result: a table in this file.
2. **Adapter interface** in `internal/launch`: `BotRun(bot, run) (argv, env, files)`, implemented per provider. Claude's moves out of `claude.go` unchanged in behaviour (tests prove it).
3. **Wire.** `BotInfo.agent`, `BotInfo.model`, `BotInfo.workers` (allowed harnesses) and their `BotPatch` fields; goldens in Go, TS and Swift.
4. **Switching harness.** A patch to `agent` ends the current home chat and starts the next on the new harness; queued and held messages move over (phase 4 item 1 keeps the history whole). The chat shows "Switched from Codex to OpenCode".
5. **Workers.** `decide.go` accepts any harness in the bot's `workers`; refuse others with a message that names the allowed ones.
6. **Guard.** Harnesses with a pre-tool hook get the existing guard through it. Harnesses without one run at most at `ask`, and the Settings picker says so.
7. **Second adapter: Codex**, then the rest in the order the spike shows is cheapest.
8. **Desktop.** The Settings harness picker lists every harness with an adapter; the rest show "Not yet".

## Tests

- Per adapter: the argv and files for a fixture bot (golden).
- e2e with the fake agents in `pocketd/e2e`: a bot on Codex answers, hands off to a bot on Claude, and starts a worker on an allowed harness; one not allowed is refused.

## Done when

Claude Code and Codex bots both pass the e2e; every other harness either passes or is marked "Not yet" with the reason from the spike.
