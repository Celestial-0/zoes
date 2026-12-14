---
name: Bug report
about: Something doesn't work. Give enough for someone else to reproduce it.
title: ""
labels: ["bug", "type: fix"]
---

<!--
Title: say what goes wrong, as a sentence a user would recognise
("Terminal: copying selected text doesn't reach the Mac's clipboard"), not "Bug in X".
Delete these comments and any section marked (optional) that you leave empty.
-->

## What happens

<!-- One short paragraph: what you did, what you saw. Quote error text and UI strings exactly. -->

## Steps to reproduce

<!--
Numbered steps from a fresh start, each one action. Include the state that matters:
project type (repo / folder / Scratch), machine (This Mac / SSH host / Cloud), agent, settings changed from default.
Paste exact commands in code blocks. Note how often it happens (always / 3 of 5 / once).
-->

1.
2.
3.

**Expected:**
**Actual:**

## Environment

<!-- Every line that applies. -->

- Zoes version: <!-- `pocketd --version` -->
- Commit (if built from source): <!-- `git rev-parse --short HEAD` -->
- OS: <!-- e.g. macOS 26.6.2 / Debian 13.8 x86_64 / iOS 26.1 -->
- Part: <!-- desktop / pocketd / iOS / web / cloud / pushrelay / protocol -->
- Remote host (if any): <!-- OS, OpenSSH version, how it's reached -->

## Logs and evidence

<!--
Relevant lines only, in code blocks, with timestamps:
`logs/pocketd.log` and `logs/desktop.log` under the Zoes home (`$POCKET_HOME`, else ~/.zoes, or ~/.anywhere
on older installs and dev builds), command output, screenshots.
Strip tokens, keys and private paths.
-->

## Cause (optional)

<!--
Only what you checked. Point at code as `path/to/file.rs` + function name, against a named commit
("on main 2fbd0f59"). Say whether it's confirmed by a reproduction or only from reading the code.
-->

## Workaround (optional)

## Possible fix (optional)

<!-- The behaviour you'd want, and any constraint a fix must respect. -->
