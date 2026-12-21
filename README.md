<p align="center">
  <a href="https://dl.zoes.dev/media/zoes-orbit-b8175923.mp4"><img src="https://dl.zoes.dev/media/zoes-orbit-b8175923.webp" alt="Meet Zoes — Run coding agents in parallel. Watch the eight-second video with sound." width="100%"></a>
</p>

<p align="center">
  <strong>Run coding agents in parallel with Zoes.</strong>
  <a href="https://zoes.dev">zoes.dev</a> · <a href="https://dl.zoes.dev/media/zoes-orbit-b8175923.mp4">Watch with sound</a>
</p>

<p align="center">
  <a href="#install"><img src="https://img.shields.io/badge/download-Zoes-9173ef?labelColor=25242b" alt="Download Zoes"></a>
  <a href="https://zoes.dev/docs/"><img src="https://img.shields.io/badge/docs-zoes.dev-4d89d9?labelColor=25242b" alt="Documentation"></a>
  <a href="https://zoes.dev/docs/agents"><img src="https://img.shields.io/badge/agents-14-299c87?labelColor=25242b" alt="14 supported agents"></a>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/github/v/release/usezoes/zoes?label=changelog&amp;color=c96749&amp;labelColor=25242b" alt="Changelog"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-6574cf?labelColor=25242b" alt="MIT license"></a>
</p>

Ask Claude Code to review open issues while Codex updates the release notes in the same repo. Zoes lets you give each agent its own Git worktree, approve commands from one inbox, and read each diff alongside the chat.

## Install

**macOS** · Homebrew

```sh
brew tap mingo023/tap
brew trust --cask mingo023/tap/zoes
brew install --cask mingo023/tap/zoes
```

**Linux**

```sh
curl -fsSL https://zoes.dev/install.sh | sh
```

**Windows** · Download and run [Zoes Setup](https://zoes.dev/download/windows). It installs for your user without admin rights.

| Platform | Requirements | Download |
| --- | --- | --- |
| macOS 13+ | Apple silicon or Intel | [Zoes.dmg](https://zoes.dev/download/mac) |
| Linux | x86-64, glibc 2.35+ | [Tarball](https://zoes.dev/download/linux) |
| Windows | x64 | [Installer](https://zoes.dev/download/windows) |
| iPhone | [Pair with a Mac over Tailscale](https://zoes.dev/docs/iphone) | [TestFlight beta](https://zoes.dev/download/ios) |

The macOS app is signed and notarized. Linux and Windows builds are unsigned. See the [install guide](https://zoes.dev/docs/install) for updates and the `zoes` CLI.

Zoes runs the agent CLIs on your machine. [Install and sign in](https://zoes.dev/docs/agents) to Claude Code, Codex, Cursor CLI, OpenCode, Pi, or another supported agent. Then [open a project and start your first session](https://zoes.dev/docs/).

## Features

### Run tasks in parallel

- **Keep edits separate.** Start a [Git worktree](https://zoes.dev/docs/worktrees) from a branch or pull request. Each agent gets its own copy of the files, and your checkout stays untouched.
- **Queue work on the [Board](https://zoes.dev/docs/board).** Assign an agent to each ticket and set how many can run at once. Cards move as agents start, need an answer, or finish.
- **[Delegate from one chat](https://zoes.dev/docs/delegation).** Ask Claude Code to hand the tests to Codex while it implements a fix. Follow both sessions and get the results in the original chat.

### Review changes and unblock agents

- **Answer requests in one [inbox](https://zoes.dev/docs/sessions).** See which agents are waiting across projects. Allow a command once, deny it, or open the conversation first.
- **Inspect a single turn.** See what changed after a prompt. [Rewind the chat](https://zoes.dev/docs/checkpoints) and choose whether to restore the files too.
- **[Review and open a pull request](https://zoes.dev/docs/review).** Stage changes, commit, and push from the session. Send a failed check or review comment back to the agent for a fix.

### Keep work running

- **Close the window and let agents run.** Sessions keep working in the background. Get a notification on your [iPhone](https://zoes.dev/docs/iphone) when an agent needs a reply.
- **[Connect another computer](https://zoes.dev/docs/hosts).** Add a Mac, Linux, or Windows host over SSH. Its projects appear in your sidebar, and its agents run on that machine.
- **Automate recurring work.** [Schedule a prompt](https://zoes.dev/docs/automations) in Zoes, or use the [`zoes` CLI](https://zoes.dev/docs/cli) to start sessions, read replies, and manage tickets from a script.

## Contributing

Open a pull request against `main`. It needs exactly one of these labels: `type: feature`, `type: fix`, `type: docs`, `type: internal`.

Before your first pull request is merged, sign the [Contributor License Agreement](CLA.md) by commenting on the pull request when the CLA bot asks.

## License

[MIT](LICENSE). Copyright (c) 2026 Minh Ngo.

The Zoes name and icon are trademarks; see [TRADEMARKS.md](TRADEMARKS.md).
