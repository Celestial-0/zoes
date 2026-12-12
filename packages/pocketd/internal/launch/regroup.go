package launch

import (
	"log"
	"os"
	"path/filepath"

	"pocketd/internal/bots"
)

// Regrouped tells the live sessions of botIDs that their groups or the hand-off rules naming them changed: a preamble
// names the shared folder of each group its bot is in, and who takes hand-offs from it. Each terminal's latest run of those bots gets its preamble rendered again, and what changed
// in it is noted for its next turn (TurnPrefix), as a resumed session is told: claude only reads
// --append-system-prompt-file at launch. A run whose session hasn't started (no preamble.sha) is left alone; it reads
// its groups as they stand when it starts. Failures are logged: the group changed either way, and the next launch
// renders the preamble afresh.
func (bs Bots) Regrouped(botIDs []string) {
	if bs.Store == nil || len(botIDs) == 0 {
		return
	}
	runs, err := bs.Store.TerminalRuns(botIDs)
	if err != nil {
		log.Printf("bots: finding the sessions a group change reaches: %v", err)
		return
	}
	for _, run := range runs {
		if _, err := os.Stat(filepath.Join(filepath.Dir(preamblePath(bs.State, run.ID)), preambleSums)); err != nil {
			continue
		}
		if _, err := bots.WritePreamble(bs.State, bs.Store, run); err != nil {
			log.Printf("bots: rendering run %s's preamble after a group change: %v", run.ID, err)
			continue
		}
		if err := bs.noteChanges(run.ID); err != nil {
			log.Printf("bots: noting run %s's group change: %v", run.ID, err)
		}
	}
}
