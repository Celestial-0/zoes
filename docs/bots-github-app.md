# Give your bots their own GitHub identity

Zoes's Software house bots (PM, Tech lead, Dev, QA, DevOps, Designer) write code, push branches and open pull
requests. You stay the client: you review the work, approve it and press Merge, and merging to `main` is what
deploys production. Bots must never be able to do that themselves.

Bots never use your own `gh` or git login. Out of the box they have no GitHub credentials at all: they code, commit,
test and run the app on your Mac, but cannot push or open a pull request. This page gives them a GitHub App of their
own. Once it is in place, bots push and open pull requests as `<your-app>[bot]`, and a ruleset on `main` stops the
App from merging or pushing there, whatever a bot tries.

It takes about ten minutes, once.

## 1. Create the GitHub App

1. On GitHub open **Settings → Developer settings → GitHub Apps → New GitHub App** (for an organization:
   the organization's **Settings → Developer settings → GitHub Apps**).
2. **GitHub App name**: anything, such as `acme-bots`. Commits and pull requests will show `acme-bots[bot]`.
3. **Homepage URL**: any URL, such as your repository's.
4. **Webhook**: untick **Active**. Zoes needs no webhook.
5. **Repository permissions**, and nothing else:
   - Contents: **Read and write**
   - Pull requests: **Read and write**
   - Actions: **Read and write**
   - Workflows: **Read and write**
   - Checks: **Read-only**
   - Metadata: **Read-only** (GitHub sets it)
6. **Organization permissions** and **Account permissions**: leave them all at **No access**.
7. **Where can this GitHub App be installed?**: **Only on this account**.
8. Press **Create GitHub App**, and note the **App ID** at the top of the next page.

## 2. Generate a private key

On the App's page, under **Private keys**, press **Generate a private key**. GitHub downloads a `.pem` file. Keep it
for step 4; after that you can delete it.

## 3. Install the App on your repositories

On the App's page open **Install App**, press **Install** next to your account, choose **Only select
repositories** and pick each repository the bots work on. You can add more later from the same page.

In a repository the App is not installed on, bots get no GitHub credentials at all: they code, commit, test and
run the app locally, and their PM asks you to install the App. They never act as you.

## 4. Tell Zoes about the App

On the Mac that runs Zoes (a Mac that linked the command before the rename has only `anywhere`, which works the same):

```sh
zoes bots github-app --app-id 123456 --key ~/Downloads/acme-bots.2026-12-03.private-key.pem
```

The key goes into your Keychain, where only pocketd reads it; the App ID goes into pocketd's config. You can delete
the `.pem` file now. Bots started from now on act as the App; bots already running keep their identity until they
restart.

To put bots back on your own login:

```sh
zoes bots github-app --clear
```

## 5. Protect `main` with a ruleset

This is the step that stops the bots. In each repository open **Settings → Rules → Rulesets → New ruleset → New
branch ruleset**:

1. **Ruleset name**: `main`. **Enforcement status**: **Active**.
2. **Bypass list**: leave it empty, or add only yourself. Never add the bots' App.
3. **Target branches**: **Add target → Include default branch**.
4. Tick:
   - **Restrict deletions**
   - **Block force pushes**
   - **Require a pull request before merging**, with **Required approvals** set to **1** or more
5. Press **Create**.

Why this is enough: a change reaches `main` only through a pull request with an approval, and GitHub never lets the
author of a pull request approve it. Every pull request the bots open is authored by the App, so the App can never
approve, and so never merge, its own work. You approve it and press Merge.

Rulesets on a private repository need GitHub Pro (personal account) or GitHub Team (organization). On GitHub Free,
use a public repository, or the classic **Settings → Branches → Branch protection rule** where your plan offers it.

## 6. Require your approval for production

A ruleset on `main` does not cover a workflow dispatch, and the App can run workflows, so production is gated by a
GitHub Environment instead: repo **Settings**, **Environments**, **production** (**New environment** if it is
missing), tick **Required reviewers** and add yourself, then **Deployment branches and tags**, **Selected branches
and tags**, add `main` and nothing else, **Save**.

DevOps checks this before the first build and builds nothing for production until it is on, and a deploy job that
carries `environment: production` then waits for your approval.

## How it works

- For each bot session in a repository the App is installed on, pocketd mints a short-lived installation token
  (one hour), and refreshes it five minutes before it runs out while any bot is running.
- git asks `pocketd git-credential` for the token each time it talks to GitHub; commits are authored as the App's
  bot user.
- `gh` reads its login from a config folder pocketd keeps for the installation, so `gh pr create` runs as the App.
- There are two modes, and no third: `ANYWHERE_BOTS_GITHUB=app`, the App's identity above, or
  `ANYWHERE_BOTS_GITHUB=none`, no GitHub credentials at all, with `ANYWHERE_BOTS_GITHUB_WHY` saying why (no App set
  up, the App not installed here, an unreadable remote, a GitHub or Keychain error). A bot never acts as you, so any
  failure to get the App's token ends in `none`, and the PM tells you once per project and points you here.
- In `none` mode a push, a PR and a workflow run all fail, and so does ssh to GitHub. The team keeps working locally.
- Either way a bot's `git`, `gh` and shells read a config folder pocketd writes for it, never yours: your
  `insteadOf` rewrites, credential helpers and `~/.zshenv` tokens cannot sign a bot's push in as you, and a bot's
  `git` cannot reach GitHub over ssh with your key.
- Your own sessions (not bots) are never changed.
