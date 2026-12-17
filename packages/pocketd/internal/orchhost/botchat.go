package orchhost

import (
	"context"
	"encoding/json"
	"log"
	"slices"
	"strings"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// spoken is what the agent in a bot's Home chat session is sent for the owner's message text: what it replies to quoted
// above it and its files' paths below, under the headings the desktop's own composer writes.
func (h *Host) spoken(session, text string, note orch.Note) string {
	var parts []string
	if note.ReplyTo != nil && note.ReplyTo.Snippet != "" {
		parts = append(parts, "> "+note.ReplyTo.Snippet)
	}
	if text = strings.TrimSpace(text); text != "" {
		parts = append(parts, text)
	}
	bot := h.engine.Store().HomeBot(session)
	if bot == "" && len(note.Files) > 0 && h.Bots != nil {
		if run, err := h.Bots.RunOfAgent(session); err == nil {
			bot = run.BotID
		}
	}
	for _, block := range []struct{ kind, title string }{{proto.FileOther, "# Attached files"}, {proto.FileImage, "# Attached images"}} {
		var paths []string
		for _, f := range note.Files {
			if f.Kind != block.kind {
				continue
			}
			path, err := h.Bots.FilePath(bot, f.FileID)
			if err != nil {
				log.Printf("bots: file %s of %s: %v", f.FileID, bot, err)
				continue
			}
			paths = append(paths, "- "+path)
		}
		if len(paths) > 0 {
			parts = append(parts, block.title+"\n\n"+strings.Join(paths, "\n"))
		}
	}
	return strings.Join(parts, "\n\n")
}

// sendFiles copies files to host, where the bot whose Home chat home is reads them.
func (h *Host) sendFiles(ctx context.Context, host, home string, files []proto.ItemFile) error {
	if len(files) == 0 {
		return nil
	}
	if h.Hosts == nil {
		return &orch.Failure{Code: orch.CodeUnavailable, Message: "Linked hosts are off"}
	}
	bot := h.engine.Store().HomeBot(home)
	for _, f := range files {
		name, data, err := h.Bots.SentFile(bot, f.FileID)
		if err != nil {
			return err
		}
		if err := h.Hosts.PutBotFile(ctx, host, bot, f.FileID, name, data); err != nil {
			return err
		}
	}
	return nil
}

// stopping has the turn a's interrupt ends say who stopped it, when a is a bot's Home chat in a turn.
func (h *Host) stopping(a *agent.Agent, payload json.RawMessage) {
	var p orch.StopPayload
	json.Unmarshal(payload, &p)
	if p.By == "" || h.Bots == nil || !inTurn(a) {
		return
	}
	home := h.engine.Store().HomeBot(a.ID())
	if home == "" {
		return
	}
	if p.By != proto.StoppedByOwner && p.By != home {
		name := "Another bot"
		if b, err := h.Bots.Bot(p.By); err == nil {
			name = b.Name
		}
		// Before the turn's result: Claude may report the end twice, and the second is known by following the first.
		a.Record(timeline.Event{Kind: "notice", Text: name + " stopped this"})
	}
	a.Timeline.StoppedBy(p.By, a.Turn() == "idle" || a.Turn() == "done")
}

// inTurn says whether a works on a turn, or was sent one that hasn't shown yet.
func inTurn(a *agent.Agent) bool {
	return a.Turn() == "working" || a.Turn() == "needsYou" || a.Starting()
}

type Stopped struct{ Turns, Workers, Queued int }

const stopWait = 10 * time.Second

// StopBot stops bot id's turns and workers, and cancels its queued workers. Jobs it handed to other bots go on: they are
// those bots' work.
func (h *Host) StopBot(ctx context.Context, id string) (Stopped, error) {
	b, err := h.Bots.Bot(id)
	if err != nil {
		return Stopped{}, err
	}
	if b.RunsOn != "" {
		if h.Hosts == nil {
			return Stopped{}, &orch.Failure{Code: orch.CodeUnavailable, Message: "Linked hosts are off"}
		}
		r, err := h.Hosts.StopBot(ctx, b.RunsOn, id)
		if err != nil {
			return Stopped{}, err
		}
		if b.RemoteHome != "" {
			// What the owner sent it waits here for the next send, as after any Stop.
			_, err = h.engine.DispatchWait(orch.NewCommand("", orch.CmdSessionStop, b.RemoteHome, orch.StopPayload{By: proto.StoppedByOwner}), stopWait)
		}
		return Stopped{r.Turns, r.Workers, r.Queued}, err
	}
	var own []proto.AgentSummary
	for _, s := range h.Registry.List() {
		if s.Bot != nil && s.Bot.ID == id {
			own = append(own, s)
		}
	}
	var tasks []orch.Delegation
	children := map[string]bool{}
	for _, s := range own {
		ts, err := h.engine.Store().Delegations(`parent_id = ? AND status IN ('queued', 'starting', 'working')`, s.ID)
		if err != nil {
			return Stopped{}, err
		}
		for _, t := range ts {
			if !t.Home() {
				tasks, children[t.ChildID] = append(tasks, t), true
			}
		}
	}
	var out Stopped
	cancel := func(t orch.Delegation) error {
		_, err := h.engine.DispatchWait(orch.NewCommand("", orch.CmdDelegateCancel, t.ParentID, orch.TaskPayload{TaskID: t.TaskID}), stopWait)
		return err
	}
	// The queued ones first, as each worker that ends starts the next one waiting; then the turns, which could start more.
	for _, t := range tasks {
		if t.Status == orch.TaskQueued {
			if err := cancel(t); err != nil {
				return out, err
			}
			out.Queued++
		}
	}
	for _, s := range own {
		a, err := h.Registry.Get(s.ID)
		if err != nil || children[s.ID] || !inTurn(a) {
			continue
		}
		if _, err := h.engine.DispatchWait(orch.NewCommand("", orch.CmdSessionStop, s.ID, orch.StopPayload{By: proto.StoppedByOwner}), stopWait); err != nil {
			return out, err
		}
		out.Turns++
	}
	for _, t := range tasks {
		if t.Status != orch.TaskQueued {
			if err := cancel(t); err != nil {
				return out, err
			}
			out.Workers++
		}
	}
	return out, nil
}

// switchContext follows only consecutive harness switches. An explicit new chat ends the chain.
func (h *Host) switchContext(id string) string {
	store := h.engine.Store()
	bot := store.HomeBot(id)
	if bot == "" {
		return ""
	}
	chats, err := store.HomeChats(bot)
	if err != nil {
		return ""
	}
	var blocks [][]proto.Item
	for i := slices.IndexFunc(chats, func(c orch.HomeChat) bool { return c.ID == id }) - 1; i >= 0; i-- {
		items, err := store.Items(chats[i].ID)
		if err != nil {
			break
		}
		blocks = append(blocks, items)
		if !slices.ContainsFunc(items, func(it proto.Item) bool { return it.Switch != nil }) {
			break
		}
	}
	slices.Reverse(blocks)
	items := slices.Concat(blocks...)
	// A kickoff greeting alone isn't a conversation.
	if !slices.ContainsFunc(items, func(it proto.Item) bool { return it.Kind == "user" && it.Origin == "" && it.ParentToolUseID == "" }) {
		return ""
	}
	t := timeline.New()
	t.Load(items)
	preview, _ := t.Context(0, 64000)
	return preview.Context
}
