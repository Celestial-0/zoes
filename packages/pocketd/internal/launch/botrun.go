package launch

import (
	"cmp"
	"crypto/rand"
	"crypto/sha256"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/daemon"
	"pocketd/internal/orch"
	"pocketd/internal/proc"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/terminal"
)

// newSessionID is a version 4 UUID from crypto/rand: the claude session id pocketd picks for a bot run and binds
// its run record to before claude starts (decision 2).
func newSessionID() string {
	var b [16]byte
	rand.Read(b[:]) // never fails: crypto/rand.Read panics rather than return an error (Go 1.24+)
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:])
}

// claudeIn is the one claude among procs that was started for session sid, by --session-id or --resume. The shell
// that wraps it and `pocketd pipe` carry sid in their argv too, but are no claude. false when there is none yet,
// or when two claim it: a run binds to one process or to none.
func claudeIn(procs []proc.Proc, sid string) (int, bool) {
	pid, n := 0, 0
	for _, p := range procs {
		if daemon.Provider(p.Argv) == providers.Claude.ID && slices.Contains(p.Argv, sid) {
			pid, n = p.Pid, n+1
		}
	}
	return pid, n == 1
}

// preamblePath is where bots.WritePreamble puts run's preamble: outside the bot's folder, so a bot can't edit what
// it is told.
func preamblePath(st, run string) string { return filepath.Join(st, "bot-runs", run, "preamble.md") }

// start makes s's run when its bot has none, renders the run's preamble, and sets what the run decides: the mode
// (its effective mode, no looser than the launch asked, decision 4, and ask at most on a harness the guard can't
// reach), and the bot's model and effort when the bot sets them and the run is on the bot's own harness (decision 27).
func (bs Bots) start(s *proto.LaunchSpec, now int64) *Failure {
	s.Access = botAccess(s.Provider, s.Access)
	b := s.Bot
	if b.Run == "" {
		kind := cmp.Or(b.Kind, botstore.KindChat)
		approver := b.Approver
		if approver == "" && kind == botstore.KindChat && b.Parent == "" {
			approver = botstore.Owner // a chat root is the owner's own: every client of this host is the owner's
		}
		run, err := bs.Store.NewRun(botstore.RunSpec{BotID: b.ID, Kind: kind, Parent: b.Parent, Group: b.Group, Project: s.Project,
			Automation: b.Automation, Access: s.Access, Approver: approver, Tools: b.Tools}, newSessionID(), now)
		if err != nil {
			return fail("bots_unavailable", "pocketd couldn't start this bot's run: "+err.Error())
		}
		b.Run = run.ID
	}
	run, err := bs.Store.Run(b.Run)
	if err != nil {
		return fail("bots_unavailable", "pocketd couldn't find this bot's run")
	}
	bot, f := bs.fill(b, run)
	if f != nil {
		return f
	}
	if f := bs.preamble(run); f != nil {
		return f
	}
	// A launch starts a new claude session on the run's session id, so it starts with this preamble.
	if err := bs.started(run.ID); err != nil {
		return fail("bots_unavailable", "pocketd couldn't write this bot's preamble")
	}
	// No looser than the access and plan orch stepped this launch down to (decision 4): a parent the owner
	// switched to Ask, or put in plan, keeps its children there.
	s.Access = botstore.Strictest(run.EffectiveMode, s.Access)
	if bot.Harness() == s.Provider {
		s.Model, s.Effort = cmp.Or(bot.Model, s.Model), cmp.Or(bot.Effort, s.Effort)
	}
	return nil
}

// restore is the run a saved bot session comes back as: its own. It renders the preamble again and fills b.
// claude --resume keeps the preamble its session started with, so what changed since is noted for its next turn.
func (bs Bots) restore(b *bots.Bot) (botstore.Run, *Failure) {
	run, err := bs.Store.Run(b.Run)
	if b.Run == "" || err != nil {
		return botstore.Run{}, fail("bots_unavailable", "pocketd couldn't find this bot's run")
	}
	if _, f := bs.fill(b, run); f != nil {
		return botstore.Run{}, f
	}
	if f := bs.preamble(run); f != nil {
		return botstore.Run{}, f
	}
	if err := bs.noteChanges(run.ID); err != nil {
		return botstore.Run{}, fail("bots_unavailable", "pocketd couldn't write this bot's preamble")
	}
	return run, nil
}

func (bs Bots) preamble(run botstore.Run) *Failure {
	path, err := bots.WritePreamble(bs.State, bs.Store, run)
	if err != nil || path != preamblePath(bs.State, run.ID) {
		return fail("bots_unavailable", "pocketd couldn't write this bot's preamble")
	}
	return nil
}

// fill sets b to who run is, as summary.bot shows it, and returns the bot record.
func (bs Bots) fill(b *bots.Bot, run botstore.Run) (botstore.Bot, *Failure) {
	bot, err := bs.Store.Bot(run.BotID)
	if err != nil {
		return botstore.Bot{}, fail("bots_unavailable", "This bot is gone")
	}
	*b = bots.Bot{Role: bot.TemplateKey, ID: bot.ID, Name: bot.Name, Run: run.ID}
	return bot, nil
}

// A run's claude session keeps the preamble it started with: claude --resume ignores a new
// --append-system-prompt-file. preamble.sha, beside preamble.md, holds the hashes of what the session was last told
// (its sections, one per line), and changed.md what it must be told in its next turn.
const (
	preambleSums    = "preamble.sha"
	changedNote     = "changed.md"
	changedNoteHead = "Your instructions changed since this chat started:"
)

// preambleHeads open the sections of a preamble (bots.Preamble): who the bot is, each rule file, the group
// folders, who takes hand-offs, the soul and the notes. A soul's own headings stay inside its section.
var preambleHeads = []string{"# Who you are", "## Rules for every bot", "## Your first run", "## Rules for a worker",
	"## Group folders", "## Who takes hand-offs from you", "## Your soul", "## The soul of ", "## Your notes", "## Notes of "}

type section struct{ head, text string }

// sections splits a preamble at its own headings, in order.
func sections(text string) []section {
	var out []section
	for line := range strings.Lines(text) {
		trimmed := strings.TrimRight(line, "\r\n")
		if slices.ContainsFunc(preambleHeads, func(h string) bool { return strings.HasPrefix(trimmed, h) }) || len(out) == 0 {
			out = append(out, section{head: trimmed})
		}
		out[len(out)-1].text += line
	}
	for i := range out {
		out[i].text = strings.TrimSpace(out[i].text)
	}
	return out
}

// sums is a preamble's preamble.sha: the hash of each section and its heading, one per line.
func sums(text string) string {
	var b strings.Builder
	for _, s := range sections(text) {
		fmt.Fprintf(&b, "%x %s\n", sha256.Sum256([]byte(s.text)), s.head)
	}
	return b.String()
}

// changes is what a session told the preamble whose sums are told must hear of text: each new or changed section
// in full, and the heading of each one dropped. "" when nothing changed.
func changes(told, text string) string {
	known := map[string]bool{}
	heads := map[string]bool{}
	for line := range strings.Lines(told) {
		sum, head, _ := strings.Cut(strings.TrimRight(line, "\n"), " ")
		known[sum+" "+head], heads[head] = true, true
	}
	var parts []string
	now := map[string]bool{}
	for _, s := range sections(text) {
		now[s.head] = true
		if !known[fmt.Sprintf("%x %s", sha256.Sum256([]byte(s.text)), s.head)] {
			parts = append(parts, s.text)
		}
	}
	for line := range strings.Lines(told) {
		if _, head, _ := strings.Cut(strings.TrimRight(line, "\n"), " "); head != "" && !now[head] {
			parts = append(parts, "(No longer part of your instructions: "+strings.TrimLeft(head, "# ")+".)")
		}
	}
	if len(parts) == 0 {
		return ""
	}
	return changedNoteHead + "\n\n" + strings.Join(parts, "\n\n")
}

// started records that run's session starts with the preamble it has now: nothing to tell it.
func (bs Bots) started(run string) error {
	dir := filepath.Dir(preamblePath(bs.State, run))
	text, err := os.ReadFile(preamblePath(bs.State, run))
	if err != nil {
		return err
	}
	if err := writeAtomic(filepath.Join(dir, preambleSums), sums(string(text))); err != nil {
		return err
	}
	if err := os.Remove(filepath.Join(dir, changedNote)); err != nil && !os.IsNotExist(err) {
		return err
	}
	return nil
}

// noteChanges writes what run's resumed session must be told of its fresh preamble, or removes the note when it
// was told everything. A run with no preamble.sha is told all of it.
func (bs Bots) noteChanges(run string) error {
	dir := filepath.Dir(preamblePath(bs.State, run))
	text, err := os.ReadFile(preamblePath(bs.State, run))
	if err != nil {
		return err
	}
	told, err := os.ReadFile(filepath.Join(dir, preambleSums))
	if err != nil && !os.IsNotExist(err) {
		return err
	}
	note := changes(string(told), string(text))
	if note == "" {
		if err := os.Remove(filepath.Join(dir, changedNote)); err != nil && !os.IsNotExist(err) {
			return err
		}
		return nil
	}
	return writeAtomic(filepath.Join(dir, changedNote), note)
}

// TurnPrefix is the block the next turn sent to the bot run shown in terminal starts with, taking that turn to be
// the owner's. TurnPrefixFor says what a turn of any origin is told.
func (bs Bots) TurnPrefix(terminal string) string { return bs.TurnPrefixFor(terminal, orch.OriginUser) }

// TurnPrefixFor is the block a turn of origin (an orch.Origin*; "" is the owner's) sent to the bot run shown in
// terminal starts with: what changed in its instructions since its session started, once. "" for a session that is
// no bot, or one with nothing to be told. serve sets Daemon.TurnPrefix to it, and the daemon calls it before each
// turn it sends a claude chat, with the origin of that turn's timeline mark.
func (bs Bots) TurnPrefixFor(terminal, origin string) string {
	if bs.Store == nil || terminal == "" {
		return ""
	}
	run, err := bs.Store.RunOfTerminal(terminal)
	if err != nil {
		return ""
	}
	return bs.changed(run.ID)
}

// changedPath is the note of what changed in run's instructions that its session has not been told.
func changedPath(state, run string) string {
	return filepath.Join(filepath.Dir(preamblePath(state, run)), changedNote)
}

// changed is what changed in run's instructions since its session started, once: "" when it was told everything.
func (bs Bots) changed(run string) string {
	note, err := os.ReadFile(changedPath(bs.State, run))
	if err != nil {
		return ""
	}
	// The session is told now: it knows the preamble as it stands.
	if bs.started(run) != nil {
		return ""
	}
	return string(note)
}

// writeAtomic writes text to path (0600) by one rename.
func writeAtomic(path, text string) error {
	f, err := os.CreateTemp(filepath.Dir(path), "."+filepath.Base(path)+"-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if _, err := f.WriteString(text); err != nil {
		f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), path)
}

// bindWait is how long pocketd looks for a run's claude after it spawned or restored it.
var bindWait = 30 * time.Second

// bindProcess binds run to the claude its session started in t, its pid and start time, once it appears. Until
// then the guard denies every tool call of the run; after bindWait, an error, the run stays unbound, and so denied.
func (l *Launcher) bindProcess(runID string, t *terminal.Terminal) error {
	run, err := l.Bots.Store.Run(runID)
	if err != nil {
		return err
	}
	for deadline := time.Now().Add(bindWait); time.Now().Before(deadline); time.Sleep(50 * time.Millisecond) {
		pid, ok := claudeIn(procsIn(t.Pid()), run.SessionID)
		if !ok {
			continue
		}
		started, err := proc.Started(pid)
		if err != nil {
			continue
		}
		err = l.Bots.Store.BindProcess(runID, pid, started)
		if err != nil {
			log.Printf("bots: run %s: %v", runID, err)
		}
		return err
	}
	log.Printf("bots: run %s: no claude on session %s after %s; its tool calls stay denied", runID, run.SessionID, bindWait)
	return fmt.Errorf("pocketd found no claude on session %s after %s", run.SessionID, bindWait)
}

// bindResumed binds a restored run once the daemon has spawned its Terminal and its agent attached; its process
// too when byProcess, on a harness whose process pocketd finds by the run's session id.
func (l *Launcher) bindResumed(runID, terminalID string, byProcess bool) {
	defer l.botTerms.Delete(terminalID)
	deadline := time.Now().Add(bindWait)
	for ; byProcess && time.Now().Before(deadline); time.Sleep(100 * time.Millisecond) {
		if t := l.d.Terminals.Get(terminalID); t != nil {
			l.bindProcess(runID, t)
			break
		}
	}
	for ; time.Now().Before(deadline); time.Sleep(100 * time.Millisecond) {
		if a, ok := l.agentIn(terminalID); ok {
			if err := l.Bots.Store.Bind(runID, terminalID, a.ID); err != nil {
				log.Printf("bots: run %s: %v", runID, err)
			}
			return
		}
	}
}

// procsIn are the processes running in the Terminal whose shell is root.
func procsIn(root int) []proc.Proc {
	pids, _ := proc.Tree(root)
	var out []proc.Proc
	for _, pid := range pids {
		if p, err := proc.Read(pid); err == nil {
			out = append(out, p)
		}
	}
	return out
}

// botTitle is a bot session's title: the bot's name, or "<bot> worker N" for a worker.
func (l *Launcher) botTitle(b bots.Bot) string {
	run, err := l.Bots.Store.Run(b.Run)
	if err != nil || run.Kind != botstore.KindWorker {
		return b.Name
	}
	return workerTitle(b.Name, run.BotID, l.d.Agents.List(), l.Bots.Store.RunOfAgent)
}

// workerTitle numbers a new worker of bot after the workers of bot among the live agents.
func workerTitle(name, bot string, live []proto.AgentSummary, runOf func(agent string) (botstore.Run, error)) string {
	n := 1
	for _, a := range live {
		if r, err := runOf(a.ID); err == nil && r.Kind == botstore.KindWorker && r.BotID == bot {
			n++
		}
	}
	return name + " worker " + strconv.Itoa(n)
}

// RunBot is who run is, as summary.bot shows it; nil for a run the store doesn't have. serve sets state.RunBot to it.
func (bs Bots) RunBot(run string) *bots.Bot {
	if bs.Store == nil {
		return nil
	}
	r, err := bs.Store.Run(run)
	if err != nil {
		return nil
	}
	b := &bots.Bot{}
	if _, f := bs.fill(b, r); f != nil {
		return nil
	}
	return b
}
