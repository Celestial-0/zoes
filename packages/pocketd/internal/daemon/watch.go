package daemon

import (
	"context"
	"maps"
	"slices"
	"strings"
	"time"

	"pocketd/internal/proc"
	"pocketd/internal/terminal"
)

var WatchEvery = 250 * time.Millisecond

// ArgvWait is how long the watch leaves a terminal whose foreground group holds a Partial process, mid-exec, for its
// argv to show. Past it, that process is taken by its kernel name, so one whose argv never shows can't hold the
// terminal's watch forever.
var ArgvWait = time.Second

func (d *Daemon) Watch(ctx context.Context) {
	tick := time.NewTicker(WatchEvery)
	defer tick.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-tick.C:
			d.poll()
		}
	}
}

func (d *Daemon) poll() {
	all := d.Terminals.All()
	for _, t := range all {
		d.observe(t)
	}
	d.watch.Lock()
	d.argv.keep(func(id string) bool {
		return slices.ContainsFunc(all, func(t *terminal.Terminal) bool { return t.Info().ID == id })
	})
	d.watch.Unlock()
	for _, pr := range d.exited() {
		d.endAgent(pr)
	}
	d.looked()
}

// exited finds agents whose terminal closed before a poll saw them leave.
func (d *Daemon) exited() []*presence {
	d.mu.Lock()
	defer d.mu.Unlock()
	var gone []*presence
	for _, pr := range d.present {
		select {
		case <-pr.t.Done():
			gone = append(gone, pr)
		default:
		}
	}
	return gone
}

// observe looks at t's foreground for the agent in it. midExec is true when it left t for a later look because one of
// the group was mid-exec.
func (d *Daemon) observe(t *terminal.Terminal) (midExec bool) {
	d.watch.Lock()
	defer d.watch.Unlock()
	text, procs, read := foreground(t)
	if !read {
		// A holder too busy to answer says nothing about the agent in it.
		return false
	}
	if d.argv.wait(t.Info().ID, procs, time.Now()) {
		// Nor does a group caught mid-exec, before argv tells an agent and its options, or which of it is the agent.
		return true
	}
	t.SetForeground(text)
	provider, p, ok := agentProc(procs)
	d.mu.Lock()
	pr := d.present[t.Info().ID]
	d.mu.Unlock()
	if pr != nil && (!ok || p.Pid != pr.pid) {
		d.endAgent(pr)
		pr = nil
	}
	switch {
	case ok && pr == nil:
		d.attach(d.startAgent(t, provider, proc.WithEnv(p)))
	case !ok:
		d.absent(t)
	}
	return false
}

// foreground lists the group even when it is the terminal's own process:
// that is where a Pocket-spawned or exec'd agent runs. read is false when the
// group couldn't be read. The processes come without their environment, which only a new agent's start asks for.
func foreground(t *terminal.Terminal) (text string, procs []proc.Proc, read bool) {
	pgid, err := t.Pgrp()
	if err != nil {
		return "", nil, false
	}
	if pgid <= 0 {
		return "", nil, true
	}
	pids, err := t.Group(pgid)
	if err != nil {
		return "", nil, false
	}
	for _, pid := range pids {
		if p, err := proc.ReadArgv(pid); err == nil {
			procs = append(procs, p)
		}
	}
	if pgid == t.Pid() || len(procs) == 0 {
		return "", procs, true
	}
	leader := procs[0]
	if i := slices.IndexFunc(procs, func(p proc.Proc) bool { return p.Pid == pgid }); i >= 0 {
		leader = procs[i]
	}
	return strings.Join(leader.Argv, " "), procs, true
}

// argvWaits holds, by terminal, since when each Partial process in its foreground group has shown no argv.
type argvWaits map[string]map[int]time.Time

// wait reports whether terminal id's group, read as procs at now, is left for a later look: one of it is Partial,
// and has been for less than ArgvWait. Even beside an agent read in full: the one mid-exec may be the agent, as one
// that precedes it.
func (w *argvWaits) wait(id string, procs []proc.Proc, now time.Time) bool {
	var since map[int]time.Time
	waiting := false
	for _, p := range procs {
		if !p.Partial {
			continue
		}
		at, ok := (*w)[id][p.Pid]
		if !ok {
			at = now
		}
		if since == nil {
			since = map[int]time.Time{}
		}
		since[p.Pid] = at
		waiting = waiting || now.Sub(at) < ArgvWait
	}
	switch {
	case len(since) == 0:
		delete(*w, id)
	case *w == nil:
		*w = argvWaits{id: since}
	default:
		(*w)[id] = since
	}
	return waiting
}

// keep forgets the terminals live doesn't hold, as once they close.
func (w argvWaits) keep(live func(id string) bool) {
	maps.DeleteFunc(w, func(id string, _ map[int]time.Time) bool { return !live(id) })
}
