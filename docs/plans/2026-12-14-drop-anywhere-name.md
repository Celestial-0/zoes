# Drop the Anywhere name from code agents read

Zoes was called Anywhere. User-visible text and `~/.zoes` already moved (`docs/plans/2026-11-26-rebrand-zoes.md`), but code, the MCP server and living docs still say `anywhere`, so agents working on this repo copy the old name into new code. After this, anything new is named Zoes, and every `anywhere` left is either history or a compatibility shim.

One PR, one release. Hard rule: nothing an existing user has breaks — no lost data, permissions, updates or pairings, no crash.

## What changes

1. **Tell agents.** `CLAUDE.md` gets a short section: Anywhere is Zoes's old name; new code, names and docs say Zoes; `docs/plans`, `docs/orchestrators`, `docs/designs`, `docs/mobile` predate the rename, read Anywhere there as Zoes; the names under *Stays* are kept on purpose. `CONTEXT.md` is titled `# Zoes`, its entries say Zoes and `~/.zoes`, and it gains `**Anywhere**: Zoes's former name. _Avoid_`. Living docs say Zoes: `docs/adr/*` (0004's title, 0003's `~/.anywhere/backgrounds`), `README.md` (keeps "`anywhere` still works"), `.claude/skills` (the `verify-anywhere` skill becomes `verify-zoes`), `.agents/skills`, `.ui-review` docs.
2. **MCP server `anywhere` becomes `zoes`.** `mcp/server.go` (`serverInfo`, `realm`), `orchhost/orchhost.go` (config key, ACP server name, `--allowedTools=mcp__zoes__*`), `e2e/fakeclaude/mcp.go`. Codex's `ownServers` (`codex/session.go:593`) lists `zoes`, `zoes-direct` and keeps `anywhere`, `anywhere-direct` for sessions started before the upgrade.
3. **Tools `anywhere_*` become `zoes_*`** (thread, queue, pending_request, background_wait, workflow_stop). The old names still run but are not listed, the way `toolkit.go` already maps `anywhere_environment_*`; generalise that to the `anywhere_` prefix. Update `DirectOnly`, `orch/decide.go` texts, and the bots plugin (`bots/plugin/agents/pm.md`, `skills/agency-process/SKILL.md`).
4. **`html_render` is recognised under both names** on desktop (`chat/src/timeline.rs`) and iOS (`ChatModel/Timeline.swift`), so old transcripts keep their pages. An iOS build older than this release shows new pages as a plain tool row; accepted, iOS is beta.
5. **Rename names that live only in code:** `cmd/pocketd/anywhere.go`, `anywhere_client.go` and their identifiers, `clientId`, User-Agent, ACP `clientInfo` (pocketd `acp/session.go`, desktop `providers.rs`), `__anywhere_ipc__`, `__anywhere_copied__`, `__anywherePick`, the ssh-keygen comment, web demo `AnywhereDesktop`/`AnywhereTour`, `package.json` name, and test names such as `…_one_anywhere_made`. Test fixtures that use "anywhere" as a sample project name become another name.
6. **Worktree marker** keeps its name, `anywhere` (see *Stays*).
7. **Claude plugin** `anywhere` (`daemon/plugin.go`) is named `zoes`. It is loaded per session with `--plugin-dir`, so nothing in the user's Claude settings needs migrating.

## Stays

Identity with the OS, Apple or users' machines, and deliberate compatibility:

- Bundle ids `dev.mingo.anywhere*`, launchd labels, app group, keychain ids, push topics, `push.getanywhere.dev`.
- `Anywhere.app` and its `CFBundleName`/`CFBundleDisplayName` (Sparkle updates it in place; `InfoPlist.strings` shows Zoes), `AnywhereDaemon.app` and its path (SMAppService, TCC grants; its name already reads Zoes).
- CLI alias `anywhere`, legacy `.anywhere/` config folder and `~/.anywhere` home migration, `anywhere://` deep links.
- CI and release env vars `ANYWHERE_*` and their GitHub secrets, the `anywhere` Cloudflare worker name (`packages/web/wrangler.jsonc`), the test VM `anywhere-linux` and `/tmp/anywhere-e2e` in `scripts/test-bootstrap.sh`.
- Web docs anchors containing `anywhere`, so old links keep landing.
- History docs listed in step 1, `CHANGELOG.md`, `TRADEMARKS.md`, and `.ui-review/prototypes` (dated HTML mockups).
- Names that cross a version boundary or sit in users' data: the worktree marker file `anywhere` (a desktop or a host's pocketd from before the rename reads only that name, so a second `zoes` marker would only add a write and, on hosts, a round trip per worktree), git refs `refs/anywhere/checkpoints/` and `refs/anywhere/handoff/`, headers `X-Anywhere-Signature` / `X-Anywhere-Timestamp` (pushrelay, automation webhooks), the `ANYWHERE ` line protocol and `ANYWHERE_*` env of `hosts/bootstrap.sh`, the dual `ANYWHERE_ROOT_PATH`-style script vars, `ANYWHERE_BOTS_GITHUB*`, keychain service `anywhere-bots-github-app`, the bots' git email.
- The notch helper `anywhere-notch` (SwiftPM `AnywhereNotch`): its path inside the app is set by the release and bundle scripts, which can only be proven on a Mac release build. Rename it with those scripts in a separate change.
- Test data that exercises these legacy names (home migration, `.anywhere` config folder, legacy marker, old tool names).

No CI check guards against the old name; the `CLAUDE.md` section is the guard.

## Done when

- `git grep -i anywhere` outside history docs hits only *Stays* items, compatibility shims and English prose ("from anywhere").
- A session started after upgrading lists only `mcp__zoes__*` tools, and a call by an old `anywhere_*` tool name still runs. A Claude chat resumed from before sees only `mcp__zoes__*` and calls those.
- Pages from old and new transcripts render inline on desktop.
- Full checks from `CLAUDE.md` pass, plus `swift test` on ZoesKit and pocketd's Go checks.
