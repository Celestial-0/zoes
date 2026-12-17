# Isolating bot runs: options and a recommendation (2026-12-06)

Status: deferred (owner, 2026-12-06). Bots ship at Orca's level for now: Claude bots run as the owner, with the guard
hook as a speed bump and no OS boundary, as Orca Bots do. Nothing below is built. The gaps listed under "Problem" are
known and accepted; revisit this before bots read untrusted input unattended (public issues, web pages, inbound
webhooks), before a bot runs on a shared or remote machine, or when a user asks for stronger isolation.

Problem: the guard hook is a speed bump, not a boundary (interrogate-a F1, F3, F4). A bot run's Bash can read
`secrets.json`, `state/mcp/<run>.json` (connector secrets and the run's MCP bearer token, written by
`orchhost.ClaudeFlagsWith`), the Keychain item, and read/write `pocketd.db`; a process it detaches is classified as
the owner on the unix socket (`peer.Classify` falls through to `OwnerOf(pid)` at launchd). One more found while
reading: `owners.Store` says "writing home is the gate" for minting an owner token, so any bot that can write
`<home>/state/owner-tokens.json` can mint itself an owner token.

## A. Claude Code's sandbox per bot run (`--settings` JSON)

What it is: Seatbelt on macOS, bubblewrap (+ seccomp for unix sockets) on Linux/WSL2, built on
[`@anthropic-ai/sandbox-runtime`](https://github.com/anthropic-experimental/sandbox-runtime). It wraps Bash commands
"and the processes they start" ([sandboxing](https://code.claude.com/docs/en/sandboxing)); the Seatbelt profile is a
process attribute, so a `nohup … &` child that re-parents to launchd should stay sandboxed (unverified: the docs do not address detached processes). `--settings` sits above
user/project files, below managed ([settings](https://code.claude.com/docs/en/settings#settings-precedence)).
Keys ([settings reference](https://code.claude.com/docs/en/settings-reference)): `sandbox.enabled`,
`sandbox.failIfUnavailable`, `sandbox.allowUnsandboxedCommands`, `sandbox.excludedCommands`,
`sandbox.filesystem.{denyRead,allowRead,allowWrite,denyWrite}`, `sandbox.network.{allowedDomains,deniedDomains,
allowUnixSockets,allowAllUnixSockets,allowLocalBinding,strictAllowlist,allowMachLookup}`, `sandbox.credentials`.

The three questions:
- **Deny reads of specific paths: yes.** Reads are open by default; `denyRead` closes a region, `allowRead` re-opens
  inside it and wins over a broader deny, while a deny more specific than the allow stays denied (srt README). So
  `denyRead: ["~/.zoes"]` + `allowRead: [<worktree>, <bot dir>]` works even though worktrees live under `~/.zoes`.
  Writes are already limited to the working dir + `allowWrite`; `denyWrite` beats `allowWrite`.
- **Deny one unix socket, allow others: macOS yes, Linux no.** Unix sockets are blocked by default on both. macOS:
  `allowUnixSockets` is a path allowlist ("List Unix socket paths sandboxed commands can use on macOS", matched as
  `subpath`). Linux: "_Ignored_ (seccomp can't filter by path)", only `allowAllUnixSockets` (all or nothing).
- **Leave network open: effectively yes.** Outbound goes through a proxy; for a host not in `allowedDomains`,
  `bypassPermissions` = "Allowed without a prompt" (do not set `strictAllowlist`). Limits: "plain `ssh`, most
  database drivers" ignore the proxy and "can't connect"; UDP/QUIC/ICMP can't leave; TLS is not inspected.

What it does not cover: "Read, Edit, Write, WebFetch … follow permission rules instead. A `denyRead` entry doesn't
stop the Read tool"; "command hooks, local MCP servers … run with your full access". So pair it with
`permissions.deny` `Read(...)`/`Edit(...)` rules for the same paths (applied "best-effort" to Grep/Glob too,
[permissions](https://code.claude.com/docs/en/permissions)), and keep the guard for the built-in tools (that deny rules hold in `bypassPermissions` is unverified; test it).
Escape hatches to close: `dangerouslyDisableSandbox` runs unprompted in `bypassPermissions` unless
`"allowUnsandboxedCommands": false`; `failIfUnavailable: true` so a broken sandbox refuses instead of running open.
Not closed by it: the **Keychain**. The macOS profile allows `mach-lookup` of `com.apple.SecurityServer` and
`com.apple.securityd.xpc` ([macos-sandbox-utils.ts](https://github.com/anthropic-experimental/sandbox-runtime/blob/main/src/sandbox/macos-sandbox-utils.ts)),
so `security find-generic-password -w` most likely still works inside it (unverified; needs C). Anthropic's own wording: "not a
complete isolation boundary … Don't rely on any of the sandbox's restrictions … to stop a malicious command."
Windows native: "runs commands unsandboxed".

Closes: F3 file reads, F4 (db read and write, skills-folder writes via `denyWrite <bot dir>/skills`), F1 on macOS
(the pocketd socket is simply not in `allowUnixSockets`), token minting (home not writable).

## B. Owner-only verbs authenticated by a token, not by process ancestry

pocketd already has the mechanism: TCP peers and Windows socket peers become owner only by sending `ownerToken` in
hello (`wsserver.go:315`, `owners.Store`, hashed at rest). Make it the only way, on every transport: scope `Own`
verbs (`ws:draft.accept`, `ws:bot.skill.approve`, `ws:bot.connector.set`, `ws:bot.update`, pairing, settings) need a
connection that presented a valid owner token; pid ancestry may still demote (PTY scoping) but never promote.
The desktop gets its token at pairing (as `desktop.token` today) and keeps it where a bot cannot read: a Keychain
item trusted only by the signed desktop app, or a file under a path the sandbox denies. Minting must stop being
"whoever can write home": mint only through an already-owner connection or a desktop-side prompt.
Cost: no product cost; one migration (existing desktops re-pair silently on first connect), CLI owner ops use
`cli.token` as on Windows. Why it is needed even with A: Linux docker needs `allowAllUnixSockets` (opens pocketd's
socket too), Windows has no sandbox, and a "host access" bot (below) has no sandbox at all.

## C. Secrets the bot's process tree cannot read

[go-keyring](https://github.com/zalando/go-keyring) on macOS shells out to `/usr/bin/security add-generic-password`
without `-T` (unverified from source; consistent with F3), so the item trusts `/usr/bin/security` and any process of the user reads it silently (F3 proved it).
- **C1 ACL'd item:** create the item trusted only by pocketd (`security add-generic-password -T <pocketd>` or
  `SecAccess` via cgo; exact `-T` semantics unverified) and read it in-process through Security.framework (cgo; go-keyring cannot). A bot's
  `security … -w` then raises a visible macOS prompt instead of succeeding. Needs pocketd signed with a stable
  Developer ID, otherwise each update changes its cdhash and re-prompts the owner. Uses the legacy file-keychain ACL
  API; the data-protection keychain (access groups) needs entitlements and a provisioning profile.
- **C2 one sealed key:** one ACL'd Keychain item holds a master key; `secrets.json` is encrypted with it (Electron
  `safeStorage` pattern, what Orca does). One prompt per update at most, same shape on Linux/Windows.
- **C3 memory only after unlock:** strongest at rest, but every pocketd restart (updates, reboots) stops scheduled
  bots that need a connector until the owner unlocks from desktop or phone. Not worth it.
Residual in all three: connector secrets are still written to `state/mcp/<run>.json` for local MCP servers, which run
outside the sandbox. A covers that file for Bash; the clean fix later is Orca's relay (below): the agent gets a relay
address and its own token, pocketd adds the real credential per call.

## D. Prior art

| Product | What isolates a bot/agent | Source |
|---|---|---|
| Orca Bots | No OS sandbox for Claude bots: they work "as you: run commands, open and change files, and use your connected accounts"; Codex bots get Codex's sandbox unless full access ("No Codex sandbox."); advice "Add only people you'd trust at your keyboard." Tool credentials are "sealed whole on the host … the bot's agent only ever gets Orca's relay address and its own token." | [bot-access-copy.ts](https://github.com/stablyai/orca/blob/main/src/shared/bots/bot-access-copy.ts), [bot-tool-credentials.ts](https://github.com/stablyai/orca/blob/main/src/main/bots/bot-tool-credentials.ts) (read at d24064c6, 2026-12-05) |
| Claude Code | Built-in sandbox for Bash; for a boundary around the whole process, run it in the sandbox runtime or a dev container. | [sandboxing](https://code.claude.com/docs/en/sandboxing), [sandbox environments](https://code.claude.com/docs/en/sandbox-environments) |
| OpenAI Codex CLI | `read-only`, `workspace-write` (default; no network unless `[sandbox_workspace_write] network_access = true`; reads not limited to the workspace; `.git` read-only), `danger-full-access`. Seatbelt on macOS, bubblewrap on Linux. | [sandboxing](https://learn.chatgpt.com/docs/sandboxing), [approvals & security](https://developers.openai.com/codex/agent-approvals-security) |
| Hermes Agent | Terminal backends local (default), docker, ssh, singularity, modal, daytona; local with untrusted input is outside the supported posture; "Credentials are injected from a Provider store and never touch the sandbox filesystem"; `docker_forward_env` is an explicit allowlist. | [security policy](https://github.com/NousResearch/hermes-agent/security), [docs/security](https://hermes-agent.nousresearch.com/docs/security), [docker](https://hermes-agent.nousresearch.com/docs/user-guide/docker) |

Pattern across them: nobody relies on a hook; isolation is an OS sandbox or container, credentials are kept out of the
agent's reach by a relay/injection, and "full access" is an explicit, labelled owner choice.

## Recommendation: A + B + C2, with "Host access" as an explicit per-bot opt-in

1. Every bot run launches with a pocketd-written `--settings` file:
   `{"sandbox":{"enabled":true,"failIfUnavailable":true,"allowUnsandboxedCommands":false,"excludedCommands":[],
   "filesystem":{"denyRead":["~/.zoes"],"allowRead":[<worktree>,<bot dir>,<group dirs>],
   "allowWrite":[<npm/pnpm/playwright caches>],"denyWrite":[<bot dir>/skills]},
   "network":{"allowLocalBinding":true}},"permissions":{"deny":["Read(~/.zoes/state/**)","Edit(~/.zoes/state/**)",
   "Read(~/.zoes/*.token)"]}}` (paths illustrative; pocketd's home and the desktop's token file both denied).
   Mode stays `bypassPermissions`, so network stays open through the proxy.
2. B: owner verbs need an owner token on every transport; ancestry never promotes.
3. C2: one ACL'd Keychain key seals the secret store; drop go-keyring's per-item `/usr/bin/security` items.
4. A bot the owner marks **Host access** (needed for Docker) runs unsandboxed as today, labelled like Orca's "acts as
   you" line; B and C2 still hold for it. Later: connector relay instead of secrets in the MCP config.

What changes for a Software house bot:

| Need | Sandboxed bot | Note |
|---|---|---|
| docker / compose | **Does not work** ("`docker` is incompatible with the sandbox"); excluding it is a full escape (`docker run -v ~/.zoes:/x` reads and writes state, mints a token) | devops bot = Host access, or a bot-only Docker VM (e.g. Colima/Lima) sharing only the worktrees root (unverified) |
| git push | HTTPS works (proxy + osxkeychain/gh helper via SecurityServer); SSH remotes "can fail" on macOS, work on Linux | set HTTPS remotes, or list `$SSH_AUTH_SOCK` in `allowUnixSockets` (macOS only) |
| npm / pnpm install | Works through the proxy; postinstall scripts now sandboxed (a gain) | caches in `allowWrite` |
| Playwright | Linux: Playwright launches Chromium without its own sandbox by default (unverified here). macOS: unproven (Mach lookups, browser to localhost bypassing the proxy) | spike first; Playwright MCP runs outside the sandbox and can open `file://` state, so do not give it to sandboxed bots unwrapped |
| Network | Any TCP host via proxy; not ssh, DB drivers, UDP/QUIC | remote DBs need Host access or an HTTP API |
| Reading the rest of the disk | Still allowed (`~/.ssh`, `~/.aws`) unless also denied | product choice; Orca leaves it open |
| Windows | No sandbox; B and C2 are the only protection | same as Orca/Codex |

Proof before shipping: rerun interrogate-a's adversarial tests (`TestAdvAA*`, `TestAdvAGuardLetsThrough`) as real
sandboxed runs on macOS and Linux, plus `launchctl submit`, `osascript`, `security find-generic-password` and a
detached child dialling the socket; each must fail.
