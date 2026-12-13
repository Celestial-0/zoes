# One sidebar for all machines

Prototype: `.ui-review/prototypes/one-sidebar.html`. Open it in a browser; the step bar on top jumps between the screens below. Keep it on **Menu** (key 1); Strip and Load were not chosen. The **Design** section is the spec; the prototype shows it moving. Where they disagree, this file wins.

## Why

The sidebar shows one machine at a time. A project on a Mac and a VPS is two projects, in two Spaces, matched by folder name. To see all the work, the user switches between Spaces.

The user wants to manage everything in one place: choose a machine when a session starts, move a running session to another machine, and let agents use linked machines. Three things are in the way:

- **A project belongs to a machine.** Project keys carry the host (`//host/path`), and 35 files in `pocket` read `Space`.
- **Agents use hosts without asking.** `delegate_task` runs on any linked host, with the caller's access. `anywhere_environment_unlink` removes a host with no card.
- **A task on a host runs on the wrong code.** Its worktree starts from the host's default branch. The caller's commits and uncommitted changes aren't there (`mcp/tools_a.go`).

## Words

- **Machine**: this Mac, an SSH host, a Zoes Cloud machine or a Boat machine.
- **Coordinator**: the pocketd on the user's own computer. It holds the SSH links to the hosts.
- **Move**: a session goes on in another machine. Today's handoff.
- **Task**: work an agent delegates with `delegate_task`.

`CONTEXT.md` loses **Space** and gains **Machine**. **Project** becomes "one repository, on one or more machines".

## Decisions

### Projects

1. The sidebar lists one row per project. Checkouts of one repository on different machines are one project, matched by git remote with `same_origin`'s rules (`handoff/src/checks.rs`): SSH and HTTPS forms of one URL are equal.
2. The merge is a view. pocketd on each machine keeps its own projects and ids. The desktop groups them.
3. Two clones of one repository on the same machine stay two projects. The other machines' checkouts join the first one in the user's order.
4. A folder with no remote is not merged. Its menu has **Same project as…** to merge it by hand, and **Separate** undoes a merge. The choice is saved in `desktop.json`.
5. Project settings split in two:

   | Shared by the project | Kept per machine |
   |---|---|
   | Name, colour, icon | Folder path |
   | Setup and teardown scripts | GitHub account, agent accounts |
   | Dev URL | Hidden agents |
   | Default agent, model, effort | |

   Setup and teardown can be overridden for one machine.
6. The desktop writes a shared setting to every machine that has the project (`project.set`). An offline machine gets it when it reconnects. On the first merge, this Mac's values win. If this Mac doesn't have the project, the first machine in the user's order wins.

### Sidebar

7. The machine column, the machine header and the switcher go away. The sidebar shows every machine's projects and sessions together.
8. A row's leading icon says where it runs: the branch on this Mac, that machine's icon in its colour on any other. While the session has a status (working, waiting, needs you), the status takes the icon's place on every machine, as it does today. The tooltip gives the machine's name and state.
9. Rows on an offline machine are dimmed and stay in place. Opening one shows the part of the conversation already loaded, with **Reconnect**. A sleeping Boat machine keeps its moon.
10. The sidebar's header, where the machine's name is today, becomes a filter: **All machines** or one machine. ⌃⌘1–9 pick a machine in the filter, and ⌃⌘0 picks all.
11. Adding, editing and watching machines happens in Settings › Machines. The **Add a machine** sheet keeps today's two steps (SSH details, then the pocketd install checklist) and gains a third, **Agents on gpu**: Claude Code, Codex and Pi as pocketd finds them there (not installed, installed but signed out, signed in), each with **Install** (the install command run there by its pocketd, as `agent_cli` does on this Mac today) and **Sign in**, the same sign-in Settings › Accounts runs today on that host: Claude Code (`claude auth login`) opens claude.ai and takes back the code it shows, pasted into the sheet; Codex (`codex login --device-auth`) shows a one-time code to enter in the browser. Pi has no sign-in in Zoes; it keeps its own (`/login` in its chat, or a model API key), so its row ends at Install. Logins stay on the host. **Skip for now** is allowed; the composer then asks for the missing agent (16).
12. A Scratch session can run on any machine.
13. A Space's own theme goes away with the Space. The window keeps one theme, This Mac's. A host's colour stays, as its icon's colour.

### Starting a session

14. The composer always shows the machine. It starts on the machine this project last used, or on this Mac.
15. If that machine is offline, the choice stays, Send is off, and the composer offers **Reconnect**. Zoes never switches to another machine by itself.
16. A session starts only on a machine that has the project. When it doesn't, Send is off and the composer says "zoes isn't on vps. Set it up before you start." with **Set up on vps**. Setting up clones to `~/code/zoes` (the folder can be changed) and shows its progress under the composer. No session, tab or sidebar row exists until it is done; the typed prompt stays in the composer. The same goes for the agent: when the chosen agent has no signed-in account on that machine, Send is off and **Sign in on vps** opens that machine's sign-in from Settings › Accounts, which already runs it in a terminal there.
17. The host clones from the project's remote with its own git login. When a GitHub SSH remote is refused, it tries HTTPS. Git never waits for input (`GIT_TERMINAL_PROMPT=0`, `BatchMode=yes`).
18. When the host can't read the repository, the composer shows two choices: **Sign in to GitHub on vps** (opens a terminal there for `gh auth login`, then retries) and **Copy from this Mac**. Copy sends the full history as a git bundle over SSH and sets origin. The host then can't push until it has a login. The choice is remembered for that machine.
19. Zoes never copies an SSH key or a token to a host, and never forwards the SSH agent.
20. A project with no remote can't be cloned. The other machines are greyed out, with the reason.
21. The branch menu lists branches on the chosen machine and on the remote.

### Moving a session

22. A move is a move, not a copy. The sidebar keeps one row, whose icon changes.
23. Moving an idle session starts at once. When a turn is running, the user chooses **Move when it finishes** (the default) or **Stop it and move now**.
24. While a move waits:
    - the session says "Moves to vps when Claude finishes", with **Cancel**;
    - a question or a permission ask keeps it waiting;
    - new messages are held and go to the agent on the new machine;
    - subagents and tasks that still run keep it waiting. **Stop it and move now** stops them too.
25. The old agent stops only once the new one has opened. A move that fails leaves the session usable where it was.
26. The old worktree stays on disk and leaves the sidebar. The session shows "Moved from this Mac · 14:32" with **Open old folder** and **Delete it**. Ignored files such as `.env` are not sent to an SSH host. Boat keeps its own rule (`2026-12-11-boat-machines.md`, decision 14).
27. Claude and Codex keep their full transcript. Other agents start from a summary, and the same line also offers **View old conversation**, read-only.
28. The coordinator runs the move, so it goes on with the app closed. If the Mac sleeps, the move continues from its last finished step.

### What agents may do

29. Each machine has a setting, **Agents on other machines can**:

    | Value | Meaning |
    |---|---|
    | **Ask me first** (default) | A card in the calling chat: Allow once, Always for this project, Deny |
    | **Run tasks** | No question |
    | **Nothing** | Agents don't see the machine |

    This Mac starts at **Nothing**: no host's agent uses it until the user says so.

30. Each machine has a **highest access** for such tasks. A task gets the lower of that and its caller's access.
31. An agent can ask to add or remove a machine. Only the user does it, from a card.
32. pocketd enforces 29–31. The MCP text only describes them. These rules don't apply to what the user does by hand.
33. The machine tools take new names: `zoes_environment_links`, `zoes_environment_link`, `zoes_environment_unlink`. The `anywhere_*` names still work and are no longer listed. The other tools are renamed in a separate PR. The MCP server's name stays `anywhere`.

### Sharing work between machines

34. `delegate_task` takes `environmentId: "auto"`. Without it, a task runs where its caller runs. Delegated sessions stay where they are today: the Session panel at the top right and the report rows in the chat. Each row adds where it runs ("Working · 1:48 · vps"), and a report says "done on vps".
35. For `auto`, pocketd drops the machines that can't take the task: offline, not allowed, agent not signed in, project missing, at its limit, or under high memory pressure. It then picks the one with the most free memory, then the lowest CPU over the last minute. When the caller's machine is about as free, the task stays there.
36. A placed task counts against its machine at once, so ten tasks sent together spread out.
37. Each machine has a limit on agents running at once. The default comes from its memory, and Settings can change it. When every machine is full, tasks wait in a queue.
38. A task on another machine runs on the caller's code. pocketd packs the caller's commits and uncommitted changes as a git bundle with only what the other machine lacks. The task gets a worktree of its own there.
39. If the code can't be sent, the task fails and says why. It never runs on other code.
40. The result returns as a branch, `zoes/task-<name>`, and is never merged by Zoes. The calling agent gets the summary and the branch name. A task that changed nothing returns only its summary.
41. The worktree there is deleted once the result is back. If fetching the result fails, it stays.
42. A bundle over 50 MB shows its size and asks before it is sent.

### Agents on a host

43. Agents on a host can use other machines in two ways. Both are off until the user turns them on.
    - **Through the Mac.** The host's pocketd reports a task request on the connection the Mac already holds. The Mac checks it against 29–30 and runs it. The host gets no key and no address. This works while the Mac is awake.
    - **By a link.** "vps1 can run tasks on vps2" works with the Mac asleep. The Mac sets up both ends.
44. A link is one-way, belongs to one pair, ends after 30 days unused, and can be revoked from the Mac. It can start, follow and cancel tasks. It can't open a shell or read files.
45. No host ever holds a key to the Mac. A Mac accepts tasks from hosts only when its own setting (29) allows it.

## Design

Graphite Dark, as the app is today. Use the tokens in `theme/src/theme.rs` and the parts in `ui/src/ui.rs`; no new colours. Rules from `docs/DESIGN.md` hold everywhere: a popover's trigger shuts it on a second press, a press outside shuts it, Esc shuts it, rows act on click. Motion: popovers and sheets open with today's spring from their trigger; a step that finishes swaps its spinner for a tick with no movement. Copy below is final unless marked.

Shared marks:

- **Done tick**: `ui::seal` (green `badge` with white `check-seal`), never a bare `check`. Used for finished steps, signed-in agents and ended tasks.
- **In progress**: the app's `spinner`, 12–13 px, `TEXT_3` track.
- **Machine icon**: `laptop` for this Mac, `server` for an SSH host, `boat` for Boat, the cloud glyph for Zoes Cloud; tinted with the machine's colour (This Mac stays `TEXT_2`).
- **Needs you**: the `WAITING` dot (`status-needs`).

### D1. Sidebar row (decision 8)

Where: `sidebar/sessions.rs` through `ui::worktree_row`, which already puts `mark` in the glyph's slot.

| Session | Leading slot (16 px) | Trailing |
|---|---|---|
| This Mac, no status | `branch` / `worktree` icon, as today | diff `+n −n` |
| Other machine, no status | machine icon in machine colour | diff |
| Any machine, working / waiting / needs you | the status mark, as today | diff |
| Machine offline | machine icon; whole row at the offline opacity used for dimmed rows today | diff, dimmed |

- Tooltip on the row: `<title> — <machine name>`, plus ` · offline` when it is.
- A move changes only the icon; the row keeps its place and selection.

### D2. Sidebar header filter (decision 10)

Where: `sidebar/header.rs`, replacing the machine name and `spaces/switcher.rs`.

- Trigger: a pill in the header, `All machines ⌄`, or `<machine icon> vps ⌄` when filtered.
- Popover (min 250 px), rows in this order: `All machines` (`layout-grid`, ⌃⌘0), separator, one row per machine with its icon and ⌃⌘1–9 (offline ones add a `TEXT_4` "offline"), separator, `Manage machines…` (`settings`) which opens Settings › Machines. The current choice has a trailing check.
- Filtering hides sessions on other machines and projects with nothing on the chosen one. Project order, pins and folds don't change.
- The choice is saved in `desktop.json`.

### D3. Composer: machine chip (decisions 14–15)

Where: `modals/new_session/machine.rs` (loses `twin`, `landing`, `Space`) and the chat composer.

The chips under the composer read: `<machine> ⌄ · <project> ⌄ · Worktree · <branch>`. The machine chip comes first. In a running session it shows `<machine>` and opens the move picker (D6); the branch chip shows the real branch.

**Picker: Menu.** The chip opens a popover above it.

- New session: header `Run on`, one row per machine (icon, name, sub-line), separator, `Add a machine…` (opens Settings › Machines).
- Running session: header `Move to`, same rows. The current machine has a trailing check.
- Sub-lines: `Has zoes`, `No zoes yet`, `Runs here now`; offline machines are disabled and say `offline`.
- Picking a machine while a turn runs replaces the list in the same popover with: `<icon> Move to vps` / "Claude is still working." / `Move when it finishes ⏎` (`clock`, the default) / `Stop it and move now` (`bolt`) / separator / `← Other machines`. Picking while idle moves at once.

### D4. Composer notes: offline, set up, access, sign-in (decisions 15–18)

Where: under the chips, in place of today's "isn't on this machine" note. One note at a time, in this priority. While any is shown, **Send is off** (the arrow at `TEXT_4` on `FILL_3`), the typed prompt stays, and no session, tab or row exists.

| State | Look | Copy | Actions |
|---|---|---|---|
| Machine offline | note row, machine icon | `vps is offline. Its agents keep running there.` | `Reconnect` (becomes spinner + `Connecting…`) |
| Reconnect failed | note row, machine icon; the first sentence in `FAILED_TEXT` | the host's reason, see D7 | per reason, see D7 |
| Project not on it | note row, `info` | `pushrelay isn't on vps. Set it up before you start.` | `Set up on vps` (primary, small) |
| Setting up | card | title `<icon> Setting up pushrelay on vps`; steps `Connect to GitHub as vps` · `Clone into ~/code/pushrelay` (14 MB once done) · `Check out main` | none; each step: `·` waiting, spinner now, seal done |
| Copying instead | same card | steps `Bundle pushrelay on this Mac` · `Send it to vps over SSH` · `Unpack into ~/code/pushrelay` | none |
| Host can't read the repo | card with `WAITING` dot | title `vps can't read mingo023/marketing on GitHub`; body `Sign in on vps, or copy the repository from this Mac over SSH. A copy works right away, but vps can't push until it signs in.` | `Copy from this Mac` (`laptop`, secondary), `Sign in to GitHub on vps` (`github`, primary) |
| Signing in to GitHub | note row, spinner | `Waiting for gh auth login in vps's terminal…` | `Cancel` (back to the card above) |
| Agent not signed in there | note row, agent icon | `Claude Code isn't signed in on vps.` | `Sign in on vps`: opens the agent sign-in sheet (D11) over the window |
| Ready after set-up | note row, seal | `pushrelay is ready on vps.` (after a copy: `… It can't push until it signs in to GitHub.`) | none; Send is on |

A failed clone shows its one-line reason in the card in `FAILED_TEXT` with `Try again`.

### D5. New session row creation

Send creates the session at once, as today: tab, sidebar row under the project, the machine icon (or working mark) in the row. A session that was set up by copying shows one line at the top of its chat: `Copied from this Mac · vps can't push yet` with `Sign in to GitHub`.

### D6. Moving (decisions 22–28)

- **Start**: through the picker (D3). An idle session moves at once.
- **Waiting** (turn running, "when it finishes"): a note above the composer, `clock` icon, `Moves to vps when Claude finishes`, actions `Cancel` (ghost) and `Move now`. The composer placeholder becomes `This goes to vps`; a message sent now shows as a held bubble with a small `Goes to vps` label above its text, and is delivered on the new machine.
- **Moving**: a card in the chat, `<icon> Moving to vps`, steps `Pack 3 commits and 4 changed files` (212 KB) · `Send to vps` · `Open Claude there with this conversation`. The composer is off.
- **Moved**: a divider line in the chat (`line` style: hairline both sides, `TEXT_3` 12.5 px): `<new machine icon> Moved from this Mac · 14:32  Open old folder  Delete it`. Links are underlined text buttons. `Open old folder` reveals the old worktree in Finder (`cx.reveal_path`), and reads `Opened in Finder` for 1.6 s. `Delete it` runs `git worktree remove` on the old machine; when the folder changed after the move it asks first. After deleting: `Old folder deleted`. Moved from another host: only `Moved from vps · 14:32`, no actions. Non-Claude/Codex agents add `View old conversation`.
- **Failed**: the card's step turns `FAILED_TEXT` with the reason; the session stays usable where it was, `Try again`.

### D7. Offline session and a failed reconnect (decisions 9, 15)

Rows dimmed (D1). Opening one shows what's loaded, the D4 offline note with `Reconnect`, and Send off. A Boat machine asleep shows its moon, as today.

When Reconnect fails, the note keeps its place and says why, using the words Settings › Machines already uses (`hosts::failure_message`), and offers what that row's menu offers (`settings/ssh_hosts.rs`, `actions`). Nothing else changes: the session stays on its machine, its prompt stays, Zoes never moves it or starts it elsewhere.

| Failure | Note | Buttons |
|---|---|---|
| `TimedOut`, `NoSuchHost`, `Refused`, `Dropped`, `Other` | e.g. `Can't reach build-box. Check it's on and on your network.` | `Machine settings` (ghost), `Try again` |
| `Auth` | `build-box didn't accept your SSH keys. Check you can run ssh build-box in Terminal.` | `Use password` (opens the row's password form in Settings › Machines), `Try again` |
| `UnknownKey`, `KeyChanged` | the message as is | `Machine settings` only; a changed key is never accepted from here |
| `NotRunning` | `Zoes is stopped on build-box.` | `Install` (runs the pocketd install checklist), `Try again` |
| `Throttled` | `… Trying again shortly.` | none; spinner while pocketd retries on its own |
| `Unpaired` | the message as is | `Reconnect` |

`Machine settings` opens Settings › Machines with that machine selected. In a new session the user can also pick another machine from the chip; Zoes doesn't suggest one.

### D8. Agent asks to use a machine (decision 29)

The same card as a tool permission today (`chat/permission.rs`): it takes the composer's place, `SURFACE` with a `WAITING` border at 35 %, and works with the same keys. No new layout.

- Header: `WAITING` dot, `Allow Claude to use vps?`, then `TEXT_3` `Claude is paused until you answer`.
- Body, the `FILL_2` strip: machine icon · `Run on vps` (`TEXT_2`, medium) · the task's title in mono, `Run the Linux tests`.
- One `TEXT_3` line under it, only what the user needs to decide: `Edits only, in its own worktree. Sends your 4 uncommitted files with it.` Leave out what didn't change (no uncommitted files: drop the second sentence).
- Buttons, right: `Deny esc` (ghost, `FAILED`), `Always for zoes` (ghost), `Allow once ⏎` (primary).
- After `Always`: a line in the chat, `Claude can use vps for zoes  Change` (`Change` opens Settings › Machines on vps). The task then shows in the Session panel (D9).
- The machine name comes from pocketd's record, never from the agent's text.

### D9. Delegated work (decision 34)

Nothing moves. Delegated sessions stay in the **Session** panel at the top right of the chat (`delegated/panel.rs`, `delegated/session.rs`) and in the chat's report rows (`delegated/reports.rs`). The only change is the machine:

- Panel row, second line: `Working · 1:48 · <machine icon 12 px> vps`. Phase colour and glyph as today. On this Mac nothing is added.
- `Host vps unreachable` (today's `unreachable_label`) keeps its place.
- Report rows, expanded: `<agent icon> <title>  done on <icon> vps · No changes` or `· Branch zoes/task-desktop-tests`.
- Under the Delegated list, `TEXT_3` 11.5 px, only when some task used `auto`: `Placed by free memory. Each task got your uncommitted code and returns a branch.`

### D10. Settings › Machines (decisions 11, 29–31, 43–44)

Where: `settings/machines.rs`. The nav keeps `Zoes Cloud` and `Machines` under a **Machines** group.

- Bar: title `Machines`, line `3 ready · 1 can't connect`, `Add machine` (primary, `machine-plus`).
- Table, as today: icon · name with sub-line (`Ubuntu 24.04 · 32 GB` / `Offline`) · CPU bar · Memory bar · `Agents n of max`. Clicking a row selects it.
- Under it, the selected machine's name with icon, then one card of three rows:
  - `Agents on other machines can` / sub-line per value — segmented `Ask me first` · `Run tasks` · `Nothing`. Sub-lines: Ask: `A card asks you each time, unless you said "Always" for that project.` Run: `Agents start tasks here without asking.` Nothing: `Agents don't see this machine. You can still use it yourself.`
  - `Highest access for their tasks` / `A task never gets more than this, or more than the agent that sent it.` — segmented `Ask` · `Edits` · `Auto` · `Full`; disabled (42 % opacity) under `Nothing`.
  - `Agents at once` / `More than this wait in a queue.` — stepper − n + (1–32).
- For a host, a second card (phase 5; hide until then):
  - `Agents on vps can use other machines` / `Through this Mac, while it's awake. vps gets no key to it.` — `ui::toggle`.
  - One row per other host: `vps can run tasks on build-box` / `A direct link. Works while this Mac sleeps. Ends after 30 days unused.` — toggle.

### D11. Add a machine (decision 11)

One sheet that walks through three steps; `settings/machines/sheet.rs` (`sheet()`, 560 px, `R_DIALOG`, scrim, close button, footer with fine print and two large buttons). Esc, the ✕ or the scrim close it; closing during step 2 cancels the install.

1. **`Add a machine`**: today's form, unchanged. `Address` + `Port` (96 px), `Username` + `Password`, the key note `Signs in with your SSH keys and ~/.ssh/config.` with `Use a key file…`. Fine print `Nothing is changed in your ~/.ssh`. Buttons `Cancel`, `Connect`. An empty address shows `Enter the address you'd give ssh.` under the fields in `FAILED_TEXT`. Enter submits.
2. **`Installing pocketd`**: the existing checklist (`hosts/src/checklist.rs`), steps `Check the host` · `Download pocketd` · `Verify the download` · `Unpack pocketd` · `Install pocketd` · `Set up the service` · `Start pocketd`, each with spinner then seal. Title becomes `gpu is ready.` when done. Fine print `root@gpu.mingo.dev · Ubuntu 24.04 · 32 GB`. Buttons `Cancel`, `Continue` (on when done). A failure shows today's `Couldn't install pocketd` and its reason.
3. **`Agents on gpu`** (new). Intro `Install the agents you'll run on gpu and sign each in there. You can do this later in Settings › Agents and Accounts.` Then one row per agent, read from that machine's pocketd:

   | Agent | Not installed | Installed, signed out | Ready |
   |---|---|---|---|
   | Claude Code (`claude`) | `Not installed · curl -fsSL https://claude.ai/install.sh \| bash`, `Install` | `Installed · not signed in · Signs in at claude.ai, then you paste its code here`, `Sign in` (primary) | seal, `Signed in as <account>` |
   | Codex (`openai`) | `Not installed · curl -fsSL https://chatgpt.com/codex/install.sh \| sh`, `Install` | `Installed · not signed in · Signs in with a one-time code in your browser`, `Sign in` | seal, `Signed in as <account>` |
   | Pi (`pi`) | `Not installed · npm i -g @earendil-works/pi-coding-agent`, `Install` | — | seal, `Installed · Pi keeps its own login: /login in its first chat, or a model API key` |

   Installing: spinner in the icon's place, `Installing on gpu…`, `Cancel`. Install commands come from `agents::providers` (`install.command`), run on the host by its pocketd. Fine print `Logins stay on gpu. Nothing is copied from this Mac.` One button: `Skip for now` (secondary) until an agent is ready, then `Done` (primary). Done adds the machine to the table and selects it.

**Sign-in, inside the same sheet.** `Sign in` swaps the sheet's body for the existing sign-in view of Settings › Accounts (`settings/accounts/sheet.rs`), run on that host; it does not open a second sheet. Title `Sign in to Claude Code on gpu`. Footer: only `Cancel`, which returns to the agent list.

- Claude Code (`claude auth login`, `pastes_code`): status `◌ Finish signing in to Claude Code in your browser…` with the machine name right; `Open again` (`external`), `Copy link` (`link`), and the 250 px code field `Paste the code claude.ai shows` with `↩ Enter` once it has text. Sending the code finishes it.
- Codex (`codex login --device-auth`): status `◌ Enter this code in your browser to sign in to Codex…`; the code in 20 px mono semibold with `Copy code` (`copy`); `Open again`, `Copy link`. No code field. It finishes on its own.
- Both: `Terminal output` disclosure (chevron) showing the CLI's lines in a `FILL_2` mono block.

### D12. Removed

`spaces/switcher.rs`, `spaces/header.rs`, `spaces/cards.rs`, `spaces/theme_card.rs`, `spaces/wash.rs`, the machine column in the rail. Space-only strings go with them. `spaces/offline.rs` and `spaces/open.rs` move under `sidebar/` if still used.

## Limits

- **Zoes Cloud machines.** The desktop links them itself (`agents/direct`); pocketd doesn't. Phase 1 covers them. Moving to them keeps today's path in the desktop, and tasks can't run on them, until pocketd can link them.
- **iOS** doesn't change in these phases.
- **The Mac must be awake** to run a move, and to place a host's task that has no link.

## Replaced decisions

- `2026-11-18-spaces.md`: all of it.
- `2026-11-30-host-to-host-handoff.md`: 3 (the source stays) and 5 (the desktop runs every step).
- `2026-12-11-boat-machines.md`: 2, only "in the Space it was in", and 20, for a moved session's old copy.

## Open

- The default limit on agents per machine. Measure a Claude session's memory first, then set the formula.

## Phases

Each phase ships on its own. Write its task-by-task plan when it starts.

### 1. One sidebar (decisions 1–21)

1. **Refactor.** A `project::merged` module: checkouts in, projects out, with no GPUI. pocketd's `registry.list` gains each project's `origin`. Nothing changes on screen.
2. **Sidebar.** Rows from merged projects, the machine icon, dimmed offline rows, the filter (D1, D2, D7, D12). Remove `spaces/switcher.rs`, `spaces/header.rs` and the rail's machines. Migrate pins, groups and order from `//host/path` keys.
3. **Shared settings.** The split in 5, fan-out, and the write that waits for an offline machine.
4. **Composer.** Last-used machine per project, and the offline block (D3, D4). The Menu picker (D3). `modals/new_session/machine.rs` loses `twin` and `landing`.
5. **Set up before start** (D4, D5). A pocketd verb that clones with progress, the HTTPS retry, the refusal's two choices, and the full-history bundle (`handoff/src/prepare.rs` does this for Boat).

6. **Agents on a new machine** (D11 step 3). pocketd runs a provider's install command on request (today `agent_cli` installs only on this Mac); the sheet reuses the Accounts sign-in view per host.

Done when: a repository on a Mac and two hosts is one row; its sessions from all three sit under it; a session starts on a host that never had the project; and 66 sessions with 1200 changed files still draw within the 5–7 ms baseline.

### 2. Permission (29–33)

1. pocketd: the per-machine policy in `pocketd.db`, checked in `orch` before any remote launch, message or removal.
2. The card (D8), the controls in Settings › Machines (D10), and the new tool names.

Done when: an agent on a machine set to Ask can't start anything there without the card; `unlink` can't remove a host without it; a task never runs above the machine's highest access; and a client without the card gets a refusal, never a silent allow.

Upgrade: every host already added starts at **Ask me first**, and the release notes say so.

### 3. Moving (22–28)

1. **Port** `crates/handoff` (about 2,100 lines of Rust) to Go in a new `internal/move`, with its tests. (`internal/handoff` is taken: it is the file one pocketd leaves the next on upgrade.) The desktop starts a move and shows what pocketd reports.
2. A move as a saved state machine in `pocketd.db`: waiting, packing, sending, opening, moved, failed. It resumes after a restart.
3. The picker's two choices, held messages, the moving card, the moved line (D6), and locking the old session.

Done when: a move set to wait finishes with the app closed; killing pocketd at each step loses no work and never leaves two live sessions; and moving back works the same way.

### 4. Sharing work (34–43, through the Mac)

1. Send the caller's code and bring the result back as a branch, for a named machine. The machine in the Session panel and reports (D9).
2. `auto`: the filter, the score, the limits and the queue, as a pure function over `stats` readings.
3. Task requests from a host through the Mac.

Done when: a task on a host sees an uncommitted edit made on the Mac; its change comes back as a branch; and ten `auto` tasks sent at once spread by free memory and respect every limit.

### 5. Links between hosts (43–45)

Start with a spike. The candidate: vps1 makes a key, and vps2's `authorized_keys` gets it with `restrict,command="pocketd link serve <id>"`. sshd then refuses a shell, files and forwarding by itself, and pocketd serves only the task verbs.

Done when: with the Mac asleep, an agent on vps1 runs a task on vps2; the same key can't open a shell, read a file or forward a port; and a revoked link stops working at once.

## Security checks for every phase

- A host is treated as hostile. Names, titles and text from it are data, shown plain and never run.
- No credential of one machine is sent to another.
- The machine a card names comes from pocketd's records, not from the agent's text.
- Every remote task, move and link is logged by pocketd with who asked and who allowed it.
