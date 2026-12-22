# Zoes

Watch and drive coding agents running on a Mac, from the desktop app and the phone.

## Language

**Terminal**:
One PTY that pocketd owns. A terminal the desktop opens runs the user's login shell, which starts any agent inside it, and ends only when that shell exits. One started with `pocketd run` runs its command directly. It belongs to the Local it was opened in, else to the worktree holding its launch directory, for life.
_Avoid_: pane, PTY session, pocketd session

**Project**:
One repository on one or more machines, or a folder with no remote, added to Pocket. Checkouts on different machines with the same git origin share one project; two clones on one machine stay separate. Projects are listed on the sidebar in the user's order, by name or by recent activity, under Pinned, a Group or Other. Selecting it selects its main worktree, the repository's own checkout; with nothing open there, the new session page shows instead. A terminal launched on this Mac outside every project adds its folder as a project while the folder has terminals, unless the user keeps it; a folder that isn't a repository is its own only worktree. Removing a project closes its terminals, deletes its Tickets, Automations and Locals, and leaves its folder on disk.
_Avoid_: repository, repo, folder

**Machine**:
This Mac, an SSH host, a Zoes Cloud machine or a Boat machine. The sidebar currently lists this Mac, SSH hosts and Boat machines together; direct Cloud machines remain in Settings. Its header filters to All machines or one machine (⌃⌘0–9). Each machine has an icon, colour and name managed in Settings › Machines. The composer chooses where a session starts, using the project's last-used machine or This Mac. An offline machine's sessions stay in place, dimmed; reconnecting keeps them there. Scratch can run on any machine.
_Avoid_: Space, machine view, workspace

**Worktree**:
A git worktree of a project, listed under it on the sidebar by its name: the name of its folder, which stays when its branch changes. A project lists its main worktree, the worktrees that the user or an automation's run created in Pocket, and the ones the user imported. It doesn't list a worktree that Pocket made for a session an agent started, such as a delegated session's. A folder in any other worktree belongs to the main one. One Pocket creates starts on a new branch of the same name. Deleting a worktree closes its terminals and removes its folder but keeps its branch; the main worktree can't be deleted. Its terminals are laid out in tabs and splits; the sessions in them are its session list.
_Avoid_: workspace, branch

**Local**:
A named place over a project's own checkout, listed under the project with its worktrees. Its Locals share files, index and branch; each has its own terminals, tabs and sessions. Every project has one over its main worktree, which can't be deleted and is listed only while it has a terminal or tab open; deleting another closes its terminals and leaves the files alone.
_Avoid_: workspace, branch workspace

**Scratch**:
A place with no project: a folder Zoes makes under `~/.zoes/sessions` (`~/.anywhere/sessions` on installs whose home hasn't moved), an empty git repository of its own, with its own terminals, tabs and session list. The sidebar lists them above Projects, under Sessions. pocketd knows each as a Project; only the sidebar and the new session page tell them apart. One is made when a session is sent with No project picked, which is what the Sessions `+` starts on. Deleting one closes its terminals and removes its folder.
_Avoid_: project-less workspace

**Group**:
A named, coloured box of projects on the sidebar that the user makes, folds and drags projects into. Deleting it leaves its projects in Other, the projects in no group.
_Avoid_: folder, section

**Pinned**:
The sidebar's top box of the projects, worktrees and Locals the user pinned. A pinned project leaves its group until it's unpinned or moved.
_Avoid_: favorite, starred

**Login shell**:
The shell set on the user's macOS account with `chsh`, such as fish. It stays the same no matter how the app was launched.
_Avoid_: TERM, $SHELL, default shell

**Session**:
What the session list shows as one card. Running `claude` then `codex` in a shell makes two sessions. A managed chat keeps its session when a context handoff replaces its agent. `/clear` keeps the session. It leaves the list when its last agent exits. Closing a session closes its terminal. The desktop doesn't let the user close a place's only session, except in the main worktree; deleting the place, or stopping the session's Ticket on the Board, still closes it. It belongs to its terminal's Local or worktree, wherever the agent `cd`s.
_Avoid_: card, workspace, tab

**Agent**:
A coding agent's process running in a terminal, from launch to exit: a claude, codex, cursor, grok, opencode, pi, omp, fx, hermes, antigravity, copilot, kimi, cline or vibe. A terminal runs at most one agent at a time and can run several over its life.
_Avoid_: provider session, thread

**Attached**:
An agent is attached when Pocket hears its status from the agent itself. An agent that is not attached is still listed, but shows only terminal activity and never Needs you or Done. A claude is also attached when it reports through OSC 7501 (Program Status Protocol). Only a claude or a codex reports its status from a terminal. Every other agent reports it only in a chat, where pocketd drives it over the Agent Client Protocol or pi's RPC mode; started in a terminal it runs, but is not attached.
_Avoid_: hooked, bound, connected

**Conversation**:
The Claude session, the Codex thread, or the thread another agent's CLI keeps under an id of its own, that an agent is currently on. `/clear` or `/resume` switches the agent to another conversation; the agent stays the same.
_Avoid_: session id, transcript

**Compare**:
The Changes panel's other scope, beside Uncommitted: the files a worktree changed against a branch it is compared **against**: its base (the branch it was created from) or another local or remote branch. It diffs from where the worktree left that branch to HEAD, as a pull request shows the branch. It is read-only, and each worktree remembers its own. A ref that goes away sends it back to the base.
_Avoid_: branch diff, branch scope

**Anywhere**:
Zoes's former name. Still in bundle ids, `Anywhere.app`, the `anywhere` CLI alias and legacy `~/.anywhere` paths, which existing installs rely on; new names say Zoes.
_Avoid_: using it in new names, code or docs

### Status

**Status**:
Where an agent stands, from the user's view. One of Needs you, Failed, Done, Working, Idle, in that order of urgency. A session shows its agent's status; terminals without an agent have none.

**Needs you**:
The agent can't continue until the user answers something: a permission, a question, a dialog. Clears only when answered.
_Avoid_: blocked, waiting, attention

**Working**:
The agent is running a turn.
_Avoid_: running, busy

**Done**:
A turn ended and nobody has seen it yet.
_Avoid_: finished, unread

**Failed**:
A Done turn that errored. It asks for a look before plain Done. A user interrupt is not a failure; the agent goes Idle.

**Idle**:
At the prompt, with nothing unseen.
_Avoid_: waiting, ready

**Program status**:
What an agent says about itself on its terminal: idle, working, blocked, done, error. Claude 2.1.295 and later send it once pocketd answers its query; it drives that claude's status instead of the hooks. Its `blocked` is Needs you.

**Seen**:
An agent is seen while its pane is visible in a focused desktop window, or its timeline is open on the phone. One flag for all clients; a turn that ends while seen never becomes Done.
_Avoid_: read, acknowledged

**Up next**:
The sessions that want a look, in the order to handle them: Needs you, then Failed, then Done, each oldest status change first. Seen sessions drop out because pocketd turns a seen Done into Idle.
_Avoid_: next up, queue

### Automations

**Automation**:
A prompt pocketd starts in an agent on a schedule: a name, the prompt, which agent, a folder, and either chosen weekdays at a time or every few minutes. It is enabled or paused, and can also be started by hand with Run now. pocketd owns it and keeps firing while the desktop is closed. Each run is a normal session in its folder; an agent that reports its status only in a chat runs as a chat.
_Avoid_: job, cron, task, routine

**Run**:
One firing of an automation, from its start to its end. It shows the status of its session: Starting, Working, Needs you, Done, Failed, or Stopped when its session closed first. A run that never launched is Skipped, because the Mac was asleep past the grace window or the automation was still working from the last run. An automation has one active run at a time.
_Avoid_: execution, job run, trigger, running (use Working)

### Activity

**Activity**:
One screen of every session across projects, in columns by where it stands: Idle, Working, Needs you, Done and In review. A session sits in the column its Status says, Failed with Needs you. An Idle session whose worktree's branch has an open or draft PR is In review instead: it waits on other people. That differs from the Board's In review, which holds every idle ticket. Opening a card previews the session and marks a Done or Failed one seen; Open session goes to its pane.
_Avoid_: Sessions page, Agents, dashboard

### Board

**Board**:
One screen of every project's Tickets in columns: To do, Queued, Working, Needs you, Done, In review, Merged and, when shown, Closed. A card is in the column its session's status says; it is only dragged while it has no session. pocketd owns it.
_Avoid_: kanban, task board

**Ticket**:
A piece of work on the Board: a title, a prompt, an agent, a project and the branch it starts from. Started, it gets its own Worktree and session. Closing it keeps both; a merged PR or a deleted Worktree closes it too.
_Avoid_: task, issue

**Queued**:
Started and waiting for a slot. pocketd starts the first in line while fewer Tickets than the limit are Starting, Working or Needs you.
_Avoid_: pending, backlog

### Orchestrator

**Delegated session**:
A session another session started through Zoes's tools to do part of its work: its child. It runs with its parent's access, in a new worktree unless asked to share the parent's checkout, and is an ordinary session in the sidebar. When it settles, its last reply is its result, and pocketd wakes the parent to read it. Its Done neither alerts nor enters Up next.
_Avoid_: sub-agent (Claude's in-process helpers), worker, team member

**Queue**:
The messages waiting for a session's turn to end, kept by pocketd: what the user sent mid-turn, wakes from delegated sessions, and notices of their questions. pocketd sends the first when the turn ends. A user Stop holds the user's messages until the next send and drops the rest.
_Avoid_: outbox, held sends

### Bots

**Bot**:
A Claude Code session with a fixed role, its rules, skills and model coming from a Team. It is an ordinary session that also names its bot; a bot hired by another bot is a Delegated session of it.
_Avoid_: profile, persona, agent (an agent is the CLI it runs on)

**Team**:
A set of Bots working for one project, made when the user creates it there, with the rules for how they work together and a folder of notes they share. Its PM keeps one conversation for as long as the Team lives; resetting it starts a new one and keeps the notes. Zoes ships one kind, the Software house; users can't edit it or make their own yet.
_Avoid_: crew, squad, plugin (the format it ships in)

**Software house**:
The Team that turns a request into a shipped feature or app the way an agency does: the user talks only to its PM, who clarifies the request, gets the spec approved, hires the other bots (Tech Lead, Dev, Designer, QA, DevOps), demos the result on staging and hands the go-live to the user.
_Avoid_: agency, factory

**PM**:
The Software house's only contact with the user. It writes the spec, coordinates the other bots and never writes code itself.
_Avoid_: BA, manager, lead, orchestrator

**Request**:
One thing the user asks a Software house for, from asking the PM to the go-live, with the bots the PM hires for it and its spec. Several can run at once in the same PM conversation. It ends where the user said it should, staging or production.
_Avoid_: project, ticket, job

**Context handoff**

A managed desktop chat can switch between installed chat providers on its own machine, including a linked host running a compatible service. A switch cannot increase the session’s access. The model picker stages the change. The next message carries an editable selection of history to the new agent. Returning to a compatible native conversation carries only what changed since the last switch. Clearing the selection omits the additional history and leaves the destination's existing conversation intact. The chat keeps its terminal, timeline and session ID.

**Fork**:
A new session that starts from another's conversation, the agent's own fork when it has one, else with the conversation handed over as context. It remembers its source, so it can later hand what it did back to it.
_Avoid_: branch, copy

**Design**:
One self-contained HTML page the user keeps in the Designs library, made by saving a chat's page or importing a file. It belongs to the project it was made in, lives in at most one Design folder, and has a title, a current Revision and its history. Opening it edits it in a tab beside a chat. Removing its project leaves it in the library, unlinked from the project.
_Avoid_: page, artifact, mockup, document

**Design folder**:
A named box of Designs, across projects, that the user makes in the Designs library. A name is plain text of 1 to 60 characters, unique without regard to case, and never Unfiled. Moving a Design in or out, or deleting the folder, changes nothing in it.
_Avoid_: folder (alone), group, collection, directory

**Unfiled**:
The Designs in no Design folder. It is not a folder: it can't be renamed or deleted, and deleting a Design folder moves its Designs here.
_Avoid_: Uncategorized, Other, root

**Revision**:
One saved version of a Design's HTML, numbered from 1 per Design (its content revision). Every save by the user or an agent appends one with the revision it was made from; none is edited or reordered. A save made against a revision that is no longer current is a conflict, never an overwrite. Undo and redo are new Revisions.
_Avoid_: version, snapshot, commit

**Design binding**:
The link that lets one chat's agent read, save and review one Design. The user grants it by choosing or creating the Design from that chat; folder membership or a known id grants nothing. A chat has one at a time.
_Avoid_: attachment, link, share
