package botstore

import (
	"errors"
	"strings"
	"testing"
)

func run(kind string, depth int, chain ...string) *Run {
	return &Run{ID: "run_x", BotID: chain[len(chain)-1], Kind: kind, Chain: chain, Depth: depth}
}

// Each case is one hop the chain check rules on; code "" means the hop is allowed.
func TestCheckHopRulesOnEveryKindOfHandOff(t *testing.T) {
	qa, pm, paused := &Bot{ID: "bot_qa"}, &Bot{ID: "bot_pm"}, &Bot{ID: "bot_seo", Paused: true}
	for _, c := range []struct {
		name string
		from *Run
		to   *Bot
		code string
	}{
		{"a bot hands work to a bot it shares no group with", run(KindChat, 0, "bot_pm"), qa, ""},
		{"a bot starts a worker", run(KindChat, 0, "bot_pm"), nil, ""},
		{"a session that is no bot hands work to a bot", nil, qa, ""},
		{"a session that is no bot starts a plain child", nil, nil, ""},
		{"a hand-off far below the root is allowed", run(KindDelegated, 40, "bot_a", "bot_b"), qa, ""},
		{"handing the job back up the chain is allowed", run(KindDelegated, 2, "bot_pm", "bot_tl", "bot_dev"), pm, ""},
		{"a worker hands nothing to a bot", run(KindWorker, 1, "bot_pm", "bot_tl"), qa, CodeChainTooDeep},
		{"a worker starts no worker", run(KindWorker, 1, "bot_pm", "bot_tl"), nil, CodeChainTooDeep},
		{"a bot hands nothing to itself", run(KindChat, 0, "bot_qa"), qa, CodeSelfHandoff},
		{"a paused bot takes no hand-off", run(KindChat, 0, "bot_pm"), paused, CodeBotPaused},
		{"a paused bot takes none from a plain session either", nil, paused, CodeBotPaused},
	} {
		err := CheckHop(c.from, c.to)
		switch {
		case c.code == "" && err != nil:
			t.Errorf("%s: refused with %s", c.name, err.Code)
		case c.code != "" && err == nil:
			t.Errorf("%s: allowed, want %s", c.name, c.code)
		case c.code != "" && err.Code != c.code:
			t.Errorf("%s: %+v, want code %s", c.name, err, c.code)
		}
	}
}

// A HopError is an error whose message names the bots and says what to do instead.
func TestAHopErrorTellsTheBotWhatToDoInstead(t *testing.T) {
	for code, want := range map[string]string{
		CodeChainTooDeep: "a worker hands nothing on",
		CodeBotPaused:    "QA is paused",
		CodeSelfHandoff:  "hand work to yourself",
		CodeUnknownBot:   "No bot on this host is named QA",
	} {
		var err error = &HopError{Code: code, From: "PM", To: "QA"}
		var h *HopError
		if !errors.As(err, &h) || h.Code != code {
			t.Fatalf("%s: errors.As found %+v", code, h)
		}
		if !strings.Contains(err.Error(), want) {
			t.Errorf("%s: %q, want it to say %q", code, err.Error(), want)
		}
	}
}

func TestFindAnyFindsEveryBotOnTheHostByNameWhateverItsGroups(t *testing.T) {
	f := newStore(t)
	pm := f.bot(t, Bot{Name: "PM", TemplateKey: "pm"})
	f.group(t, Group{Name: "House"}, pm)
	seo := f.bot(t, Bot{Name: "SEO watcher"})
	if got, err := f.s.FindAny(" seo WATCHER "); err != nil || got.ID != seo.ID {
		t.Fatalf("FindAny = %+v, %v; want the bot in no group, by its name in any case", got, err)
	}
	if _, err := f.s.FindAny("pm-role"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("an unknown name = %v, want ErrUnknown", err)
	}
	if _, err := f.s.FindAny("pm"); err != nil {
		t.Fatalf("PM by name = %v", err)
	}
}
