# Repo to another machine: one dialog, one loading line

Design: `.ui-review/prototypes/repo-to-machine.html`. Two flows share one mechanism:

- **Start a session** on a machine that doesn't have the project: a dialog **Add zoes to Linux** replaces the instant "Set up on Linux" run.
- **Move a session** ("Move to a host…"): a dialog **Move to another machine** replaces the machine picker. Confirm stops Claude and moves at once. There is no "after this turn" choice.

Both show progress as **one loading line** (spinner, label, Cancel). There are no step checklists, progress bars or byte counts. Failure shows inline on the same line.

## What the backend already does

- `project.setup` / `project.unbundle` already take an optional `path` (`pocketd/internal/proto/setup.go`). The desktop hardcodes `~/code/<name>` (`new_session/preparing.rs`), so picking a folder needs only desktop work.
- When the host can't read the repo, pocketd tries SSH and then HTTPS during `connect` (`projectsetup.go`). The SSH/HTTPS choice is dropped from the design.
- A move to a machine without the project already clones it (HTTPS) or falls back to sending a bundle (`move/prepare.go CloneProject`). It also copies `.env*` and `.worktreeinclude` entries (`CopyFiles`).
- No access is known only after a run fails (`SetupNoAccess`). Nothing checks it up front.

## Phase 1: desktop only, ship to test

Goal: Zoes Dev.app with the new UI on today's backend. Controls the backend can't honour yet are left out, not faked.

- [x] 0. Drop the "{project} is ready on {machine}" note unless the copy can't push (`new_session/machine.rs`).
- [x] 1. **Add dialog.** New `pocket/src/modals/add_to_machine.rs`, with its own state struct and built like `clone_project.rs`, using `form::{footer, home}`. Fields:
  - *Get it by*: segmented control, Cloning from GitHub / Copying from this Mac.
  - *Folder on {machine}*: an input, default `~/code/<name>`.

  Confirm sends `project.setup` or `project.unbundle` with the chosen `path`. Esc / ⌘↩. The dialog opens from the trigger.
- [x] 2. **Start notice.** `Blocker::Elsewhere` shows "{project} isn't on {machine} yet." with **Add to {machine}…**, which opens the dialog instead of `NewFormEvent::Setup`.
- [x] 3. **Loading line.** Replace `setup_card` and the step list with one `note`:
  - running: spinner + "Cloning {project} to {machine}…" / "Copying {project} to {machine}…" + Cancel (`project.setup.cancel`);
  - ready: nothing;
  - failed: "Couldn't add {project} to {machine}." + reason + **Change…** (reopens the dialog with the same choices) + **Try again**.

  Remove `marks()` and its tests, plus `step_line` use here if nothing else needs it.
- [x] 4. **No access.** On `Phase::NoAccess`, reopen the dialog in its no-access state. *Cloning from GitHub* carries a "No access" tag, *Copying* is picked, and Clone shows "{machine} can't read {repo} on GitHub. Sign in on {machine} or copy it from this Mac." Clone is disabled while picked. Sign in runs today's `NewFormEvent::Github`. This replaces the `NoAccess` card.
- [x] 5. **Move dialog.** Replace the `Overlay::Handoff` picker (`handoff.rs open_handoff`) with a dialog containing:
  - *To*: one row per destination (glyph, name, online dot, offline dimmed), with a sub-line "zoes is in {path}" / "No zoes yet, it'll be added first" / "Offline". Rows come from `destinations()` and the project's checkouts.
  - Subtitle: "Claude stops its current turn, then carries this conversation, {commits} and {files} over and picks up there. The folder here stays until you delete it."

  Confirm calls `begin_move(agent, machine, now: true)`. There is no *When* field. Worktree and clone paths are not editable yet (phase 2).
- [x] 6. **Move loading line.** Replace `handoff/view.rs`'s step sheet with one line above the composer:
  - moving: spinner + "Moving to {machine}…" + Cancel;
  - failed: "Couldn't move to {machine}." + reason + Cancel / Try again.

  The composer stays locked with "Prompts wait until the move finishes". Drop the failed-move modal from #752 (`Marks` stays for cancel/retry bookkeeping). Waiting moves no longer come from this desktop, but pocketd can still report `waiting` (from iOS or an older build), so show it as the same loading line.
- [ ] 7. **Build Zoes Dev.app.** `cargo build -p pocket` while iterating, then `scripts/bundle-dev.sh`. Skip full tests and clippy for this test build; run the pre-commit checks before any PR.

## Phase 2: backend for the rest of the design

Each wire change gets Go goldens, protocol schemas and ZoesKit decoding (CLAUDE.md).

- [x] 8. **Access check up front.** New verb `project.setup.check {requestId, origin}` under `project-setup.v1` (or a new cap). It runs `connect`'s `git ls-remote` only, SSH then HTTPS, and replies `project.setup.checked {requestId, access: "ok" | "no-access", reason}`. The desktop sends it when the dialog opens and caches the result per (machine, origin). While it runs, the Clone segment shows a small spinner and "Checking that {machine} can read {repo} on GitHub…" without blocking confirm. On no-access it switches to Copy unless the user already picked.
- [x] 9. **Ignored files.**
  - Listing: a new verb on the source machine lists candidates: `.env*`, `.worktreeinclude` entries, and the remaining top-level ignored files (`git ls-files --others --ignored --exclude-standard --directory`, skipping whole ignored folders), with sizes.
  - Copying: `project.setup`, `project.unbundle` and `session.move` take `files: [path]`. Setup copies them after clone/unpack. Move replaces `CopyFiles`' fixed set with the list, defaulting to today's set when it's absent.
  - Desktop: a *Copy ignored files* list with checkboxes, "n of m", All/None.
- [x] 10. **Move paths.** `session.move` takes an optional `worktree` (default `Shared/worktrees/<project>/move-<id>`) and, for a machine without the project, `into` and `method: clone|copy` (default: today's clone-then-bundle). The desktop shows *New worktree on {machine}* or, for a machine without the project, the Add dialog's *Get it by* / *Folder* section.

## Decisions

- Moving to a machine without the project keeps pocketd's own clone-then-copy and shows only *Folder on {machine}*; no *Get it by* there.
- The composer's host chip now defaults (⏎) to "Stop it and move now"; "Move when it finishes" stays as its second row.
- The *Get it by* segment can't hold a spinner, so a check under way shows as a "Checking…" badge plus the help line.
