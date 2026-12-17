package main

import (
	"fmt"
	"strconv"
	"sync"

	"pocketd/internal/botstore"
	"pocketd/internal/ops"
	"pocketd/internal/peer"
)

// reportMismatch tells pocketd that this hook claimed run with session sid under claude pid, which the run's
// record doesn't name. Best effort: the call is denied whether or not pocketd hears.
func reportMismatch(sock, run, sid string, pid int) {
	c, err := ops.Dial(sock)
	if err != nil {
		return
	}
	defer c.Close()
	if c.Send(ops.Msg{Op: "guard-mismatch", ID: run, Text: sid, Code: pid}) == nil {
		c.Recv()
	}
}

// guardMismatch is pocketd's side of a guard's report. It trusts nothing in the report but the run it names: it
// checks the claim against the record and raises Needs you once per claimed run and process.
func guardMismatch(store *botstore.Store, needsYou func(agent, text string)) func(who peer.Principal, run, sid string, pid int) {
	var mu sync.Mutex
	seen := map[string]bool{}
	return func(who peer.Principal, run, sid string, pid int) {
		text, root, ok := mismatchNotice(store, run, sid, pid, who.Terminal)
		if !ok {
			return
		}
		key := run + "\x00" + strconv.Itoa(pid)
		mu.Lock()
		first := !seen[key]
		seen[key] = true
		mu.Unlock()
		if first {
			needsYou(root, text)
		}
	}
}

// mismatchNotice is what the owner is told of a claim on run from terminal, and the chain root's agent it shows
// on; false when the record shows no mismatch or there is no live root to tell.
func mismatchNotice(store *botstore.Store, run, sid string, pid int, terminal string) (text, root string, ok bool) {
	claimed, err := store.Run(run)
	if err != nil || claimed.SessionID == sid && claimed.ClaudePID == pid && pid != 0 {
		return "", "", false
	}
	r, err := store.Root(claimed)
	if err != nil || r.Agent == "" {
		return "", "", false
	}
	name := "a bot"
	if b, err := store.Bot(claimed.BotID); err == nil {
		name = b.Name
	}
	from := "a process pocketd didn't start"
	if src, err := store.RunOfTerminal(terminal); err == nil {
		from = "run " + src.ID
		if b, err := store.Bot(src.BotID); err == nil {
			from = b.Name + "'s run " + src.ID
		}
	}
	return fmt.Sprintf("A claude started from %s claimed %s's run %s. The guard denied every call it made; %s keeps working.", from, name, claimed.ID, name), r.Agent, true
}
