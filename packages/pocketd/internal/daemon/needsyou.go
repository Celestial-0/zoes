package daemon

import (
	"cmp"
	"encoding/json"
	"fmt"
	"log"
	"slices"
	"strings"

	"pocketd/internal/agent"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// NeedsYou tells the person something a bot run cannot settle on its own: a run whose process does not match its
// record, a hand-off the chain check refused, an approval re-published from a member. text goes into agentID's chat
// as a notice, and the session waits at Needs you, its first line as the activity, until the person's next turn.
// A session that is gone is logged and skipped.
func (d *Daemon) NeedsYou(agentID, text string) {
	a, err := d.Agents.Get(agentID)
	if err != nil {
		log.Printf("needs you: %s: %v: %s", agentID, err, headline(text))
		return
	}
	a.Record(timeline.Event{Kind: "notice", Text: text})
	a.NeedsYou()
	// NeedsYou clears the activity of the phase it left, so the line is set after it.
	a.SetActivity(headline(text))
}

// headline is text's first line, cut to 80 characters, for a session's activity.
func headline(text string) string {
	line, _, _ := strings.Cut(strings.TrimSpace(text), "\n")
	if r := []rune(line); len(r) > 80 {
		return string(r[:80])
	}
	return line
}

// Route is where a bot run's permission request goes (decision 5). Root is the chain root's session, where the
// request shows and the Needs you holds; From names the asking bot ("from <bot>"); Approver is the person who
// may answer, through one of their client connections only; Unattended is set when the root is an automation
// run, whose requests are denied after broker.UnattendedTimeout.
type Route struct {
	Root       string
	From       string
	Approver   string
	Unattended bool
}

// approvable says whether someone can answer r's requests: every client of this host is the owner's today, so
// only the owner can.
func approvable(r Route) bool { return r.Approver == botstore.Owner }

// rootHold counts the member requests showing on a root, and the phase the root left for the first one.
type rootHold struct {
	open int
	left string
}

// holdRoot shows root at Needs you for a member's request.
func (d *Daemon) holdRoot(root *agent.Agent, req proto.PermissionRequest) {
	d.mu.Lock()
	if d.routed == nil {
		d.routed = map[string]*rootHold{}
	}
	h := d.routed[root.ID()]
	if h == nil {
		h = &rootHold{left: root.Turn()}
		d.routed[root.ID()] = h
	}
	h.open++
	d.mu.Unlock()
	root.NeedsYou()
	root.SetActivity(fmt.Sprintf("Approve %s from %s", req.ToolName, req.FromBot))
}

// releaseRoot ends one member request on root; after the last, root goes back to the phase it left, unless
// something else has moved it since or it waits on a request of its own.
func (d *Daemon) releaseRoot(root *agent.Agent) {
	d.mu.Lock()
	h := d.routed[root.ID()]
	if h == nil {
		d.mu.Unlock()
		return
	}
	if h.open--; h.open > 0 {
		d.mu.Unlock()
		return
	}
	delete(d.routed, root.ID())
	d.mu.Unlock()
	own := func(r proto.PermissionRequest) bool { return r.AgentID == root.ID() && r.FromAgentID == "" }
	if root.Turn() != "needsYou" || slices.ContainsFunc(d.Broker.Open(), own) {
		return
	}
	switch h.left {
	case "working":
		root.Unblocked()
	case "idle", "done":
		root.Clear()
	}
}

// BotRoute reads a session's Route from the bot store. Every bot run is routed: to the session of its chain
// root's run, or to itself when that root has none (or is itself), from its bot's name, for the approver copied
// down its chain; the route is unattended when the root is an automation run. A session that is no bot run is
// not routed.
func BotRoute(s *botstore.Store) func(agentID string) (Route, bool) {
	return func(agentID string) (Route, bool) {
		run, err := s.RunOfAgent(agentID)
		if err != nil {
			return Route{}, false
		}
		r := Route{Root: agentID, From: run.BotID, Approver: run.Approver, Unattended: run.Kind == botstore.KindAutomation}
		if b, err := s.Bot(run.BotID); err == nil {
			r.From = cmp.Or(b.Name, run.BotID)
		}
		if root, err := s.Root(run); err == nil {
			r.Root = cmp.Or(root.Agent, agentID)
			r.Unattended = root.Kind == botstore.KindAutomation
		}
		return r, true
	}
}

// QuestionToCreator says who besides the person hears a question asked in agentID's run: for an automation run,
// the home chat of the bot that created the automation (createdBy), while it shares a group with the bot the run
// runs as and is not that bot. home finds the session in a terminal.
func QuestionToCreator(s *botstore.Store, createdBy func(automationID string) string, home func(terminalID string) string) func(agentID string) (string, bool) {
	return func(agentID string) (string, bool) {
		run, err := s.RunOfAgent(agentID)
		if err != nil || run.Kind != botstore.KindAutomation {
			return "", false
		}
		creator := createdBy(run.Automation)
		if creator == "" || creator == run.BotID {
			return "", false
		}
		if _, ok, err := s.Shares(creator, run.BotID); err != nil || !ok {
			return "", false
		}
		b, err := s.Bot(creator)
		if err != nil || b.Terminal == "" {
			return "", false
		}
		to := home(b.Terminal)
		return to, to != ""
	}
}

// AgentIn is the live session in terminalID, or "".
func (d *Daemon) AgentIn(terminalID string) string {
	for _, a := range d.Agents.List() {
		if a.TerminalID == terminalID && a.Status != "closed" {
			return a.ID
		}
	}
	return ""
}

// WakeVia hands a wake text to a session through the orchestrator, queued behind a turn in progress, as a
// delegated child's question reaches its parent.
func WakeVia(e *orch.Engine) func(agentID, text string) {
	return func(agentID, text string) {
		if _, err := e.Dispatch(orch.NewCommand("", orch.CmdMessageSend, agentID, orch.SendPayload{Text: text, Origin: orch.OriginQuestion})); err != nil {
			log.Printf("wake %s: %v", agentID, err)
		}
	}
}

// automationQuestion is what the creating bot is told about a question its automation's run asked.
func automationQuestion(runAgent, title string, input json.RawMessage) string {
	return fmt.Sprintf("A run of an automation you created (%q, session %s) asks: %s\n"+
		"The person who turned the automation on sees the question on that run and answers it there. "+
		"Say here what you know that answers it; you cannot answer it in the run yourself.",
		title, runAgent, orch.QuestionText(input))
}
