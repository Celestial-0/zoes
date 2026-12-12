#!/bin/sh
# Runs the draft-acceptance verification: a fault at every database write of every accept case, a bot folder that
# can't be made, accepts of closed drafts, and random races of accepts, dismissals and expiry sweeps, all on the
# real botstore code under the race detector. Extra arguments go to go test (for example -v).
# DRAFT_SEED=<n> replays a race run; DRAFT_ROUNDS=<n> sets how many races (default 60).
set -eu
cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)/packages/pocketd"
exec go test -race -count=1 \
	-run 'TestAnAcceptFailingAtAnyWriteLeavesNothingAndARetryMakesOneSet|TestAGroupAcceptWhoseBotFolderCantBeMadeLeavesNoGroupFolder|TestAcceptsAndDismissesOfOneDraftAtOnceLetExactlyOneWin|TestADraftThatIsNotOpenMakesNothingAndAcceptAsStoredMakesTheStoredBody' \
	./internal/botstore/ "$@"
