package wsserver

import (
	"cmp"
	"context"
	"encoding/json"
	"log"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"pocketd/internal/automation"
	"pocketd/internal/broker"
	"pocketd/internal/orchhost"
	"pocketd/internal/proto"
)

// botWork is every session here and every open ask.
func (s *Server) botWork() ([]proto.AgentSummary, []proto.PermissionRequest) {
	var sessions []proto.AgentSummary
	var asks []proto.PermissionRequest
	if s.Agents != nil {
		sessions = s.Agents.List()
	}
	if s.Broker != nil {
		asks = s.Broker.Open()
	}
	return sessions, asks
}

// atWork is how many turns and workers of bot run among sessions, and the line saying what it waits on its owner for:
// its oldest ask's, "" when it waits for nothing.
func atWork(bot string, sessions []proto.AgentSummary, asks []proto.PermissionRequest) (running int, needs string) {
	own, waits := map[string]bool{}, false
	for _, a := range sessions {
		if a.Bot == nil || a.Bot.ID != bot {
			continue
		}
		own[a.ID] = true
		if a.Status == "working" || a.Status == "needsYou" {
			running++
		}
		waits = waits || a.Status == "needsYou"
	}
	i := slices.IndexFunc(asks, func(r proto.PermissionRequest) bool { return own[broker.Asker(r)] })
	switch {
	case i >= 0:
		return running, needsLine(asks[i])
	case waits:
		return running, "Needs you"
	}
	return running, ""
}

const needsMax = 80

func needsLine(r proto.PermissionRequest) string {
	if r.ToolName == "AskUserQuestion" {
		var in struct {
			Questions []struct {
				Question string `json:"question"`
			} `json:"questions"`
		}
		if json.Unmarshal(r.Detail.Input, &in) == nil && len(in.Questions) > 0 && in.Questions[0].Question != "" {
			return automation.Plain(in.Questions[0].Question, needsMax)
		}
		return "Has a question"
	}
	d := r.Detail
	switch {
	case d.Command != "":
		first, _, _ := strings.Cut(strings.TrimSpace(d.Command), "\n")
		return automation.Plain("Wants to run "+first, needsMax)
	case d.Path != "":
		verb := "edit "
		if d.Kind == "read" {
			verb = "read "
		}
		return automation.Plain("Wants to "+verb+filepath.Base(d.Path), needsMax)
	}
	return automation.Plain("Wants to use "+cmp.Or(r.ToolName, "a tool"), needsMax)
}

// botStop serves bot.stop and bots.stop: to the owner's clients, and bot.stop to the owner's pocketd on another computer
// for a bot of its that runs here.
func (c *conn) botStop(m proto.ClientMessage) error {
	shared := m.Type == "bot.stop" && slices.Contains(c.caps, proto.CapBotsHost)
	if c.s.Bots == nil || c.s.StopBot == nil || !shared && !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	// Each stop waits for its turns to hear it; the conn's other messages don't.
	ctx := context.WithoutCancel(c.ctx)
	go func() {
		if m.Type == "bot.stop" {
			n, err := c.s.StopBot(ctx, m.BotID)
			if err != nil {
				c.botDone(m.ID, err)
				return
			}
			c.send(proto.NewBotsStopped(m.ID, n.Turns, n.Workers, n.Queued))
			return
		}
		bots, err := c.s.Bots.Bots()
		if err != nil {
			c.botDone(m.ID, err)
			return
		}
		var mu sync.Mutex
		var wg sync.WaitGroup
		var all orchhost.Stopped
		for _, b := range bots {
			wg.Go(func() {
				// One that can't be stopped, as on a host that is away, doesn't keep the others going.
				n, err := c.s.StopBot(ctx, b.ID)
				if err != nil {
					log.Printf("bots: stopping %s: %v", b.ID, err)
				}
				mu.Lock()
				defer mu.Unlock()
				all.Turns, all.Workers, all.Queued = all.Turns+n.Turns, all.Workers+n.Workers, all.Queued+n.Queued
			})
		}
		wg.Wait()
		c.send(proto.NewBotsStopped(m.ID, all.Turns, all.Workers, all.Queued))
	}()
	return nil
}
