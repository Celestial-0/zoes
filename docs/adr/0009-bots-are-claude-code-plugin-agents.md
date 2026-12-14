# Bots are Claude Code plugin agents that pocketd launches

A Bot is an ordinary Claude Code session started with `--plugin-dir <plugin> --agent software-house:<role>`. The Software house ships as a Claude Code plugin, `software-house`, embedded in pocketd: one agent file per role (PM, Tech Lead, Dev, Designer, QA, DevOps) with its model, rules and skills. pocketd extracts it under `state/bots/` once per content hash and launches every Bot from it. The bots coordinate through Zoes's orchestrator: the PM hires the others with `delegate_task`'s `bot`, and each hired Bot is a Delegated session of the bot that hired it. A Team's folder, `state/teams/<team-id>/`, holds the notes and requests its Bots share; every Bot of the Team gets it with `--add-dir`.

We chose this because Tony wants Bots that run entirely on his Claude Code subscription. Zoes already launches Claude Code, resumes it, shows its chat and delegates between sessions, so a Bot needs only the flags that pick its agent; everything else a session does it keeps.

We rejected two other shapes. Hermes Agent runs its own loop and calls model APIs itself, and Anthropic bills a subscription used through a third-party harness as extra usage, so its bots would not run on the subscription. Claude Code's agent teams spawn teammates only in an interactive session, not in `-p` mode, which Zoes's chat runs; and their lead and teammates live inside one process, where Zoes can't show, resume or hand off each one as a session.

## How it works

- **The role table lives in Go** (`internal/bots`). A test checks that each role has an agent file named for it on its model (opus for PM, Tech Lead and Designer, sonnet for Dev, QA and DevOps), and that every agent file is a role.
- **The launch carries the Bot.** `LaunchSpec.Bot` is set by pocketd only; a client's spec naming one is malformed. Only claude runs Bots. The Bot is read back from the agent's argv like the rest of `state.Launch`, so a resume runs the same agent in the same Team, and the session's summary says which Bot it is.
- **A Team is pocketd's.** It is a row in `pocketd.db` (`teams`), made, reset and deleted with `team.create`, `team.reset` and `team.delete` under `bots.v1`, and sent whole as `team.list`. Creating one starts its PM: a claude chat in the project's main checkout that opens by introducing itself. A Team made with no project gets a Scratch named for it. Reset starts a new PM and keeps the folder; delete moves the folder to the Trash and leaves the sessions as ordinary ones.
- **A guard stops what only the client does.** The plugin's `PreToolUse` hook runs `pocketd guard <teams dir>`, whose absolute path is written into the extracted `hooks.json`. It denies merging a pull request (`gh pr merge`, the merge API), pushing to main or master, running a production workflow, and the PM (or any subagent of its session) writing outside its own team folder. It is a mistake-catcher for the Bots, not a security boundary: a Bot can still reach GitHub in ways it doesn't parse.

## Consequences

- Bots spend the user's Claude Code usage like any other session, and stop where its limits stop them.
- A Bot is visible, resumable and stoppable like every other session; nothing about it lives only in a process.
- Changing a Bot's rules is a pocketd release: the new plugin content gets a new folder, and the next launch or resume uses it. Old folders are not pruned.
- Bots run on this Mac only. A delegation naming a Bot to a remote Environment is refused until hosts carry the plugin.
- On GitHub a Bot is the client's GitHub App or nobody. pocketd hands a Bot session the App's installation token for
  its repository, and every failure to get one (no App set up, not installed, a remote spelling it cannot read, a
  GitHub or Keychain error) leaves the Bot with no GitHub credentials, never the client's own login, which could
  merge. A Bot's `git`, `gh` and shells read config folders pocketd writes for it, so the client's `insteadOf`
  rewrites, credential helpers, `gh` login and `~/.zshenv` tokens never apply, and a Bot's `git` cannot reach GitHub
  over ssh with the client's key. With no App the team works locally only, and the PM asks the client to install it.
- The guard reads a Bash command as the shell does (mvdan.cc/sh): through `if`, loops, `$( )`, `bash -c`, `eval`, `xargs` and the usual wrappers, refspecs in every spelling, `cd` and `git -C` before a push, and the merge, ref and dispatch endpoints of `gh api`. A push or deploy whose target it can't tell (a variable, an unreadable query) is denied with the reason. The PM's team is read from its claude's argv, and its writes are checked after links are followed. It still can't stop a Bot set on getting around it, and it doesn't read the PM's writes through Bash (`cat >`, `sed -i`). The boundary is GitHub's: the ruleset on main and the production Environment's required reviewer.
- A pushed tag deploys production in many projects, so the guard also denies every push that carries a tag (`--tags`, `--follow-tags`, a `refs/tags/` refspec, the `tag <name>` form, a bare refspec naming a local tag), `gh release create|edit|upload|delete`, and `gh api` writes to a release, `git/tags` or a `refs/tags/` ref. A local `git tag` stays allowed: the client pushes it.
- A private repo on a GitHub Free plan has no ruleset and no required reviewers, so there the boundary is a client gate job: the production workflow's first job fails unless `github.triggering_actor` is the client and the commit is on `main` with every change since the last production deploy merged by them, every deploy job `needs` it, and the team's GitHub App gets no Actions, Workflows or Variables permission, so no bot can dispatch the workflow or edit it. DevOps checks one of the two gates holds before the first build and hands the gate job to the client as a patch, since it can't push `.github/workflows/` itself.
