package mcp

import (
	"context"
	"errors"
	"fmt"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

func init() { botToolLists = append(botToolLists, memoryTools) }

func memoryTools() []Tool {
	return []Tool{tidyTool(), {Name: "remember", Group: "bots",
		Description: "Bots only. Save one fact to your memory: one line of at most 300 characters, short and current, no secrets. Your owner keeps or archives it; you read the facts they haven't archived in MEMORY.md at the start of every run. A fact you already have is not saved twice. Never write MEMORY.md yourself: pocketd rewrites it.",
		Schema:      `{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}`,
		Run:         remember}}
}

func remember(_ context.Context, c *Call) (any, error) {
	var a struct{ Text string }
	if err := c.args(&a); err != nil {
		return nil, err
	}
	b, run, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	kind, label := factSource(s, run)
	f, added, err := s.Remember(b.ID, a.Text, kind, label, time.Now().UnixMilli())
	switch {
	case errors.Is(err, botstore.ErrBadFact):
		return nil, fail(orch.CodeInvalid, err.Error())
	case err != nil:
		return nil, err
	}
	return map[string]any{"id": f.ID, "remembered": added, "state": f.State}, nil
}

// factSource is where a fact the bot saves in run comes from: its Home chat, a run of one of its wakes or a worker of
// it, or another bot that handed it the job. A turn a ticket woke runs in the Home chat, so it reads as the chat.
func factSource(s *botstore.Store, run botstore.Run) (kind, label string) {
	switch run.Kind {
	case botstore.KindAutomation, botstore.KindWorker:
		t := time.UnixMilli(run.CreatedAt)
		return botstore.SourceRun, fmt.Sprintf("run %s %d:%02d", t.Format("Jan 2"), t.Hour(), t.Minute())
	case botstore.KindDelegated:
		if len(run.Chain) > 1 {
			if from, err := s.Bot(run.Chain[len(run.Chain)-2]); err == nil {
				return botstore.SourceBot, "from " + from.Name
			}
		}
	}
	return botstore.SourceChat, "home chat"
}

func tidyTool() Tool {
	return Tool{Name: "tidy_memory", Group: "bots",
		Description: "Bots only, when pocketd asked you for your nightly memory tidy-up. Merge facts into one line each (merge: ids of two or more facts and the one-line text that replaces them) and move Kept facts to the archive (archive: ids). Only the facts pocketd listed can be tidied, each in one place; a New fact can be merged but not archived. Call it once with everything, with empty lists when nothing needs tidying: it records one change your owner can undo whole, and a call that is refused changes nothing and says why. Never write MEMORY.md yourself.",
		Schema:      `{"type":"object","properties":{"merge":{"type":"array","items":{"type":"object","properties":{"ids":{"type":"array","items":{"type":"string"}},"text":{"type":"string"}},"required":["ids","text"]}},"archive":{"type":"array","items":{"type":"string"}}}}`,
		Run:         tidyMemory}
}

func tidyMemory(_ context.Context, c *Call) (any, error) {
	var a struct {
		Merge []struct {
			IDs  []string
			Text string
		}
		Archive []string
	}
	if err := c.args(&a); err != nil {
		return nil, err
	}
	b, _, err := callerRun(c)
	if err != nil {
		return nil, err
	}
	s, err := botStore(c)
	if err != nil {
		return nil, err
	}
	tidy := botstore.Tidy{Archive: a.Archive}
	for _, m := range a.Merge {
		tidy.Merge = append(tidy.Merge, botstore.Merge{IDs: m.IDs, Text: m.Text})
	}
	done, err := s.ApplyTidy(b.ID, tidy, time.Now().UnixMilli())
	switch {
	case errors.Is(err, botstore.ErrBadTidy), errors.Is(err, botstore.ErrNoTidyOpen):
		return nil, fail(orch.CodeInvalid, err.Error())
	case err != nil:
		return nil, err
	}
	return map[string]any{"merged": done.Merged, "archived": done.Archived}, nil
}
