<img src="packages/desktop/assets/AppIcon.png" alt="" width="96">

# Zoes

Watch and drive many coding agents (Claude Code, Codex, Cursor CLI, Grok Build, OpenCode, Pi, and more) in one app. Runs on macOS, Linux, and Windows, with an iPhone app to answer agents away from your desk.

Free for individuals. Paid for teams.

<p>
  <a href="https://zoes.dev">Website</a> ·
  <a href="https://zoes.dev/download/mac">Download</a> ·
  <a href="https://zoes.dev/docs">Docs</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<img src="https://zoes.dev/assets/hero-2.gif" alt="Zoes on macOS: projects and running sessions in the sidebar, and the composer for starting a new one" width="1440">

## Features

- Sessions grouped by project and git worktree.
- A "needs you" inbox and notifications show which session is waiting on you.
- Review diffs next to the session that made the change.
- Create a worktree from a branch or a pull request and start an agent in it.
- Sessions keep running after you close the window.
- Connect another Mac, Linux, or Windows machine; its projects and sessions show up in the same sidebar. See [hosts docs](https://zoes.dev/docs/hosts).
- The `zoes` CLI starts sessions, sends prompts and manages work from a shell (`anywhere` still works). See [CLI docs](https://zoes.dev/docs/cli).
- Answer agents from your iPhone. Join the public beta on [TestFlight](https://testflight.apple.com/join/tDtJcTJJ), then see [iPhone docs](https://zoes.dev/docs/iphone) for pairing.

Supported agents and how to install them: [zoes.dev/docs/agents](https://zoes.dev/docs/agents).

## Install

**macOS** (13 or later): run `brew tap mingo023/tap && brew trust --cask mingo023/tap/zoes && brew install --cask mingo023/tap/zoes`, or download [Zoes.dmg](https://zoes.dev/download/mac) and drag Zoes to Applications.

**Linux** (x86_64): run `curl -fsSL https://zoes.dev/install.sh | sh`. Run it again to update.

**Windows** (x64): download and run [Zoes-windows-amd64-setup.exe](https://zoes.dev/download/windows). It installs for your user, without admin rights.

Both builds are unsigned. See the [install docs](https://zoes.dev/docs/install) for updating, uninstalling, the plain archives, and the `zoes` command.

## Contributing

Open a pull request against `main`. It needs exactly one of these labels: `type: feature`, `type: fix`, `type: docs`, `type: internal`.

Before your first pull request is merged, sign the [Contributor License Agreement](CLA.md) by commenting on the pull request when the CLA bot asks.

## License

[MIT](LICENSE). Copyright (c) 2026 Minh Ngo.

The Zoes name and icon are trademarks; see [TRADEMARKS.md](TRADEMARKS.md).
