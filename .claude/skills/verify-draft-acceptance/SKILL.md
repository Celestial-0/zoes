---
name: verify-draft-acceptance
description: Verify that accepting a bot's proposal (a bot, group or skill draft) in pocketd makes exactly one set, all or nothing — under racing accepts and dismissals, a failure at any write, and expired or closed drafts. Use whenever a change touches botstore's AcceptDraft, DismissDraft, ExpireDrafts, the draft acceptors (acceptBot, acceptGroup, acceptSkillDraft, makeDraftBot), the folder seeding they call, Store.change / inTx, or the draft.accept / draft.dismiss verbs in wsserver.
---

# Verify draft acceptance (pocketd)

A bot proposes a bot, a group or a skill (`propose_bot`, `propose_group`, `propose_skill`); the owner accepts or
dismisses it from a client (`draft.accept` / `draft.dismiss`). Accepting writes rows and folders. This skill checks,
on the real code, the promises in plan Tasks 17/18 (`docs/plans/2026-12-06-generic-bots-phase1.md`):

1. **One winner.** Of any accepts and dismissals of one draft at once, exactly one wins, and one set of
   bots / group / skill is made. *Harm if broken:* two copies of a team, or a team made from a dismissed proposal.
2. **All or nothing.** An accept that fails half way (after some rows or folders) leaves no row, no folder, and the
   draft open, so a retry succeeds once. *Harm if broken:* half-made bots and orphan folders under `state/bots`.
3. **The body accepted.** An accept makes exactly the body it accepted (as stored, or the owner's edits); an
   expired, dismissed or accepted draft makes nothing. *Harm if broken:* the owner approves one thing and gets another.

## Run it

```sh
.claude/skills/verify-draft-acceptance/scripts/check.sh        # ~45 s, go test -race on packages/pocketd
DRAFT_SEED=7 DRAFT_ROUNDS=300 .claude/skills/verify-draft-acceptance/scripts/check.sh -v   # replay / longer
```

Needs only the repo's Go toolchain (`packages/pocketd/go.mod`); no overlay, no network, temp dirs only.
`ok pocketd/internal/botstore` means all four checks held. A race failure prints its `DRAFT_SEED`; rerun with it.

## How it checks (tool and why)

Go has no model checker or verifier that runs on this code, and the order is already forced by the code itself:
every writer holds `Store.mu` (`Store.change`), and an accept's rows go in one SQLite transaction (`Store.inTx`) on
the store's one connection. A model of that is one atomic step and would prove little; the risk lives in the real
error paths and folder cleanup. So the check runs the real code (`packages/pocketd/internal/botstore/drafts_verify_test.go`):

- **Every write position** (`TestAnAcceptFailingAtAnyWriteLeavesNothingAndARetryMakesOneSet`): SQLite triggers on
  every table fail the k-th insert, update or delete of an accept, for k = 1, 2, … until the accept makes fewer
  writes. Four cases (bot draft with two skills; group of PM + two new bots, one the lead; skill draft for a new
  skill; skill draft replacing an approved one), each as stored and with edits: 8/7, 4/3, 2/2 and 3/3 writes.
  After each fault: same picture as before, draft open; then a retry makes what a lone accept makes, and a third
  accept gets `ErrDraftGone`.
- **A folder fault** (`TestAGroupAcceptWhoseBotFolderCantBeMadeLeavesNoGroupFolder`): `state/bots` read-only, so a
  group's folder is made and its first new bot's is refused.
- **Races** (`TestAcceptsAndDismissesOfOneDraftAtOnceLetExactlyOneWin`): 60 random rounds, each 2–24 goroutines on
  one draft: accept as stored, accept with edits, dismiss, `ExpireDrafts`, a tenth after the 14 days. At most one
  accept/dismiss wins, every loser gets `ErrDraftGone`, the winner ran before expiry, and the store equals the lone
  accept of the winner's own body (or is unchanged after a dismissal or no winner).
- **Closed drafts** (`TestADraftThatIsNotOpenMakesNothingAndAcceptAsStoredMakesTheStoredBody`).

"Picture" (`picture` in the test file) is every bots, bot_groups, group_members, bot_skills and bot_connectors row
and every folder and file (by hash) under the state folder, with ids replaced by names. A folder no row names keeps
its id with a `?`, so an orphan reads as `+ dir bots/?bot_…`. The empty `bots/` and `groups/` containers are left out.

## Scope and assumptions

- Verified: the real `AcceptDraft` / `DismissDraft` / `ExpireDrafts` with one in-process `Store`, which is how
  pocketd runs (the MCP propose tools and the wsserver verbs share it; the guard opens it read-only).
- Bounds: database faults at every write position of the four cases above; one folder fault (bot folder refused);
  races up to 24 callers, 60 rounds per run (random, seed logged). Not every disk fault (a full disk half way
  through `seedBot`'s files) and not a crash of pocketd itself (a kill between folder creation and cleanup can
  leave a folder; nothing sweeps them at start).
- Callers are checked by reading only: `internal/wsserver/drafts.go` `draftVerb` passes `edits` through and calls
  `regroupedGroup` after a won group accept; `internal/mcp/tools_drafts.go` only proposes and never accepts.

## Findings at the sync commit

- **F1 (fixed), a failed skill accept left its file.** `acceptSkill` used to write
  `state/bots/<bot>/skills/<name>/SKILL.md` before the approval committed, so a fault left a new skill's folder, or
  the new text over an approved skill's. It now stages the text under a temporary name beside SKILL.md
  (`stageFile` in `botfiles.go`), and `AcceptDraft` renames it into place (`stagedFile.show`) only after the commit,
  removing the staged file (or the skill folder it made) on failure. Every case's `leftover` is `""`: a failed accept
  leaves nothing at all. Not covered: a rename that fails after the commit (the draft is accepted, the error says so).

## When it fails

1. Read the message: it names the case, the fault position or the race (with its seed), and the picture lines
   that differ (`-` gone, `+` new).
2. **Real bug** if the product code changed and the lines show a half-made thing (`?bot_…` folder, a bot row, a
   draft not open after a failed accept, two winners). Report it in the code's words; do not loosen the check.
3. **Check out of date** if the change was intended: e.g. an accept now writes a new table (the picture lists only
   the tables above, so add it to `picture`), a new draft kind (add a case to `acceptCases`), new files a bot is seeded
   with (pictures then differ only by those, in both runs, so nothing fails). Update the test, then rerun.
4. `injected fault` missing from an error means the accept failed on its own before the fault: a setup problem.

## Coverage record

| Check | Code it covers |
| --- | --- |
| All four | `internal/botstore/drafts.go`: `AcceptDraft`, `DismissDraft`, `ExpireDrafts`, `scanDraft`, `editedBody`, `acceptBot`, `makeDraftBot`, `acceptGroup`; `internal/botstore/skills.go`: `acceptSkillDraft`, `acceptSkill`, `approve`, `approveSeeded`; `internal/botstore/botfiles.go`: `stageFile`, `stagedFile.show`; `internal/botstore/botstore.go`: `Store.change`, `Store.inTx`, `updateOne`, `insertBot`, `prepareGroup`, `insertGroup`, `addMembers`, `setLead`; `internal/botstore/folders.go`: `seedBot`, `seedGroup` |
| Read only | `internal/wsserver/drafts.go` `draftVerb`; `internal/mcp/tools_drafts.go` |

**Sync commit: `85f4371b`** (branch feat/generic-bots-p1). To see whether the check needs another look:

```sh
git diff --stat 85f4371b..HEAD -- packages/pocketd/internal/botstore/{drafts,skills,botstore,botfiles,folders,groups}.go packages/pocketd/internal/wsserver/drafts.go packages/pocketd/internal/mcp/tools_drafts.go
```

Move the sync commit forward only after you have read those diffs, confirmed the test still describes the code
(same writes, same folders, same locking), and run `check.sh` green at the new commit.

Proved able to fail at the sync commit: removing `AcceptDraft`'s folder cleanup (`os.RemoveAll(path)` over `made`)
fails the fault check with `+ dir bots/?bot_…` and `+ dir groups/grp_…`; removing the `d.Status != DraftOpen` check
and the final UPDATE's `status = 'open'` fails the race check (a losing accept gets `ErrNameTaken`, not
`ErrDraftGone`) and the closed-draft check (a dismissed draft is accepted). Writing the skill before the commit
(F1, before its fix) fails the fault check with `+ dir bots/bot:PM/skills/weekly-report`.
