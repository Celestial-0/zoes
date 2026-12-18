package orchhost

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"log"
	"slices"
	"strings"
	"sync"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/broker"
	"pocketd/internal/github"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// botWork is what the host keeps of the bots' work beyond the stores.
type botWork struct {
	recordingAsks sync.Mutex

	startsMu sync.Mutex
	starts   map[string]context.CancelFunc // each open Start card's cancel, by task id
}

// RecordAsk keeps a permission a bot's chat or worker asked its owner for in that chat, with the answer it got ("" while it
// is open), and counts anew the ones open beside it.
func (h *Host) RecordAsk(req proto.PermissionRequest, answer string) {
	session := broker.Asker(req)
	if !ownAsk(req) {
		return
	}
	if !h.engine.Store().IsHome(session) {
		if h.Bots == nil {
			return
		}
		run, err := h.Bots.RunOfAgent(session)
		if err != nil || run.Kind != botstore.KindWorker {
			return
		}
	}
	a, err := h.Registry.Get(session)
	if err != nil {
		return
	}
	h.work.recordingAsks.Lock()
	defer h.work.recordingAsks.Unlock()
	record := func(req proto.PermissionRequest, answer string, of *proto.AskPlace) {
		a.Record(timeline.Event{Kind: "ask", Ask: &proto.Ask{RequestID: req.RequestID, ToolName: req.ToolName, Detail: req.Detail, Answer: answer, Of: of}})
	}
	if answer != "" {
		record(req, answer, nil)
	}
	open := slices.DeleteFunc(h.Broker.Open(), func(r proto.PermissionRequest) bool { return !ownAsk(r) || broker.Asker(r) != session })
	for i, r := range open {
		var of *proto.AskPlace
		if len(open) > 1 {
			of = &proto.AskPlace{N: i + 1, Total: len(open)}
		}
		record(r, "", of)
	}
}

func ownAsk(req proto.PermissionRequest) bool {
	return req.ToolName != "AskUserQuestion" && req.Machine == nil
}

// Changed opens the Start card of a held worker and shows a hand-off in the chat that sent it.
func (h *Host) Changed(t orch.Delegation) {
	if h.Bots == nil || h.engine == nil {
		return
	}
	h.startCard(t)
	if t.Home() {
		h.recordHandoff(t)
	}
}

// AskStarts reopens the Start cards after a restart. It runs once the restore has listed every chat it brings back.
func (h *Host) AskStarts() {
	held, err := h.engine.Store().Delegations(`status = '` + orch.TaskQueued + `' AND awaits_start`)
	if err != nil {
		log.Printf("orchhost: held workers: %v", err)
	}
	for _, t := range held {
		if h.liveChat(t.ParentID) != nil {
			h.startCard(t)
			continue
		}
		// Workers launch only from a running chat, so Start could never start this one.
		if _, err := h.engine.Dispatch(orch.NewCommand("", orch.CmdDelegateSettle, t.ParentID, orch.TaskPayload{TaskID: t.TaskID, Status: orch.TaskCancelled, Error: "The bot's chat ended before this was started"})); err != nil {
			log.Printf("orchhost: held worker %s: %v", t.TaskID, err)
		}
	}
}

const (
	startNow = "Start"
	startNot = "Not now"
	notNow   = "Your owner said not now"
)

// startWait outlasts any owner: a card nobody answers waits as its task does.
const startWait = 365 * 24 * time.Hour

// startCard opens t's Start card while t waits for one, and closes it once it doesn't.
func (h *Host) startCard(t orch.Delegation) {
	h.work.startsMu.Lock()
	defer h.work.startsMu.Unlock()
	cancel, asked := h.work.starts[t.TaskID]
	waits := t.Status == orch.TaskQueued && t.AwaitsStart
	switch {
	case asked && !waits:
		delete(h.work.starts, t.TaskID)
		cancel()
	case !asked && waits:
		if h.work.starts == nil {
			h.work.starts = map[string]context.CancelFunc{}
		}
		ctx, cancel := context.WithCancel(context.Background())
		h.work.starts[t.TaskID] = cancel
		go h.askStart(ctx, t)
	}
}

func (h *Host) askStart(ctx context.Context, t orch.Delegation) {
	question := "Start a worker on “" + t.Title + "”?"
	input, _ := json.Marshal(map[string]any{"taskId": t.TaskID, "questions": []map[string]any{{"question": question, "header": "New work", "multiSelect": false, "options": []map[string]string{
		{"label": startNow, "description": t.Brief}, {"label": startNot, "description": ""}}}}})
	req := proto.PermissionRequest{AgentID: t.ParentID, ToolName: "AskUserQuestion", Detail: timeline.Detail("AskUserQuestion", input), OwnerOnly: true}
	var a broker.Answer
	for {
		a = h.Broker.AskFor(ctx, req, "start\x00"+t.TaskID, startWait)
		if ctx.Err() != nil {
			return
		}
		if !a.Gone {
			break
		}
		// The bot's process ended, which is no answer: its chat lives on.
		select {
		case <-ctx.Done():
			return
		case <-time.After(time.Second):
		}
	}
	cmd := orch.NewCommand("", orch.CmdDelegateStart, t.ParentID, orch.TaskPayload{TaskID: t.TaskID})
	if said := strings.TrimSpace(a.Answers[question]); a.Decision != "allow" || said != startNow {
		why := notNow
		if said != "" && said != startNot {
			why += ": " + said
		}
		cmd = orch.NewCommand("", orch.CmdDelegateCancel, t.ParentID, orch.TaskPayload{TaskID: t.TaskID, Error: why, Stopped: true})
	}
	if _, err := h.engine.Dispatch(cmd); err != nil {
		log.Printf("orchhost: start of %s: %v", t.TaskID, err)
	}
}

// recordHandoff shows hand-off t in the Home chat of the bot that sent it, and once done, what came back.
func (h *Host) recordHandoff(t orch.Delegation) {
	run, err := h.Bots.RunOfAgent(t.ParentID)
	if err != nil || run.Kind != botstore.KindChat {
		return
	}
	state := handoffState(t.Status)
	a := h.liveChat(t.ParentID)
	if a == nil {
		if err := h.engine.Store().EndHandoff(t.ParentID, t.TaskID, state); err != nil {
			log.Printf("orchhost: hand-off %s: %v", t.TaskID, err)
		}
		// The chat didn't come back from a restart; what came back goes to the one the bot has now.
		if b, err := h.Bots.Bot(run.BotID); err == nil {
			a = h.chatIn(b.Terminal)
		}
	}
	if a == nil {
		return
	}
	a.Record(timeline.Event{Kind: "handoff", Handoff: &proto.Handoff{TaskID: t.TaskID, To: t.BotID, Brief: t.Brief, State: state, StartedAt: t.CreatedAt}})
	if state == proto.HandoffDone && strings.TrimSpace(t.Summary) != "" {
		a.Record(timeline.Event{Kind: "report", Text: t.Summary, Via: &proto.Via{Kind: proto.ViaReport, From: t.BotID, TaskID: t.TaskID}})
	}
}

func handoffState(status string) string {
	switch status {
	case orch.TaskCompleted:
		return proto.HandoffDone
	case orch.TaskFailed:
		return proto.HandoffFailed
	case orch.TaskCancelled:
		return proto.HandoffStopped
	}
	return proto.HandoffWorking
}

func (h *Host) liveChat(id string) *agent.Agent {
	a, err := h.Registry.Get(id)
	if err != nil || a.Summary().Status == "closed" {
		return nil
	}
	return a
}

func (h *Host) chatIn(terminal string) *agent.Agent {
	for _, s := range h.Registry.List() {
		if terminal != "" && s.TerminalID == terminal {
			return h.liveChat(s.ID)
		}
	}
	return nil
}

// botTask is task id of bot botID: a worker it started, or work it handed on. orch.CodeNotFound when the bot has none
// by that id.
func (h *Host) botTask(botID, id string) (orch.Delegation, error) {
	if _, err := h.Bots.Bot(botID); err != nil {
		return orch.Delegation{}, err
	}
	ts, err := h.engine.Store().Delegations(`task_id = ?`, id)
	if err != nil {
		return orch.Delegation{}, err
	}
	if len(ts) == 1 {
		if run, err := h.Bots.RunOfAgent(ts[0].ParentID); err == nil && run.BotID == botID {
			return ts[0], nil
		}
	}
	return orch.Delegation{}, &orch.Failure{Code: orch.CodeNotFound, Message: "This bot has no such work"}
}

// StopTask cancels task id of bot botID, running or not.
func (h *Host) StopTask(ctx context.Context, botID, id string) error {
	b, err := h.Bots.Bot(botID)
	if err != nil {
		return err
	}
	if b.RunsOn != "" {
		if h.Hosts == nil {
			return errHostsOff
		}
		return h.Hosts.StopBotTask(ctx, b.RunsOn, botID, id)
	}
	t, err := h.botTask(botID, id)
	if err != nil {
		return err
	}
	_, err = h.engine.DispatchWait(orch.NewCommand("", orch.CmdDelegateCancel, t.ParentID, orch.TaskPayload{TaskID: t.TaskID, Error: notNow, Stopped: true}), stopWait)
	return err
}

// CloseGoal closes goal id of bot botID where the bot runs, whether or not its criteria hold.
func (h *Host) CloseGoal(ctx context.Context, botID, id string) error {
	b, err := h.Bots.Bot(botID)
	if err != nil {
		return err
	}
	if b.RunsOn != "" {
		if h.Hosts == nil {
			return errHostsOff
		}
		return h.Hosts.CloseBotGoal(ctx, b.RunsOn, botID, id)
	}
	g, err := h.engine.Store().Goal(id)
	switch {
	case err != nil:
		return err
	case g == nil || g.Owner != botID:
		return &orch.Failure{Code: orch.CodeNotFound, Message: "This bot has no such goal"}
	}
	_, err = h.engine.Dispatch(orch.NewCommand("", orch.CmdGoalUpdate, g.Session, orch.GoalPayload{GoalID: g.ID, State: orch.GoalClosed, Owner: true}))
	return err
}

// Proof is what to check before merging the PR of task id, a worker of bot botID.
func (h *Host) Proof(ctx context.Context, botID, id string) (proto.BotProof, error) {
	b, err := h.Bots.Bot(botID)
	if err != nil {
		return proto.BotProof{}, err
	}
	if b.RunsOn != "" {
		if h.Hosts == nil {
			return proto.BotProof{}, errHostsOff
		}
		return h.Hosts.BotProof(ctx, b.RunsOn, botID, id)
	}
	t, err := h.botTask(botID, id)
	if err != nil {
		return proto.BotProof{}, err
	}
	s, err := h.engine.Store().Session(t.ChildID)
	if err != nil {
		return proto.BotProof{}, err
	}
	if s == nil || s.Cwd == "" || h.ReadProof == nil {
		return proto.BotProof{Problem: string(github.NoPR)}, nil
	}
	if t.PR.Number != 0 && h.engine.Store().MergedPR(t.ParentID, t.PR) {
		return proto.BotProof{PR: &proto.ProofPR{PRRef: t.PR}, Merged: true}, nil
	}
	read, problem := h.ReadProof(ctx, s.Cwd)
	p := proto.BotProof{Tree: s.Cwd, Problem: string(problem), Behind: read.Behind}
	if pr := read.PR; pr != nil {
		p.PR = &proto.ProofPR{PRRef: github.Ref(pr.URL, pr.Number), Title: pr.Title, URL: pr.URL, Base: pr.Base, Head: s.Branch}
	}
	if problem != "" {
		return p, nil
	}
	if p.PR == nil || t.PR.Number != 0 && t.PR != p.PR.PRRef {
		return proto.BotProof{Problem: string(github.NoPR)}, nil
	}
	p.Commit, p.Gate, p.Patches = read.PR.Head, read.PR.Gate, read.Patches
	p.Checks, p.Mergeable = &read.PR.Checks, read.PR.Mergeable
	p.Diff = &proto.WorkDiff{Additions: read.PR.Additions, Deletions: read.PR.Deletions, Files: read.Changed}
	for _, test := range read.Skipped {
		p.Flags = append(p.Flags, proto.ProofFlag{Kind: proto.FlagSkippedTest, Text: test})
	}
	if out := bots.Outside(b.KeepTo, read.Files); len(out) > 0 {
		p.Flags = append(p.Flags, proto.ProofFlag{Kind: proto.FlagOutsideFolders, Paths: out})
	}
	// Bind confirmation to the inspected PR, patch, checks and warnings.
	body, err := json.Marshal(p)
	if err != nil {
		return proto.BotProof{}, err
	}
	digest := sha256.Sum256(body)
	p.Revision = hex.EncodeToString(digest[:])
	return p, nil
}

var errHostsOff = &orch.Failure{Code: orch.CodeUnavailable, Message: "Linked hosts are off"}
