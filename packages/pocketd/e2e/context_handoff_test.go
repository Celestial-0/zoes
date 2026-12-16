//go:build unix

package e2e

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
)

func previewChat(t *testing.T, p *Phone, id, provider, model string) proto.ContextPreview {
	t.Helper()
	p.Send(map[string]any{"type": "agent.handoff.preview", "id": "prev", "agentId": id, "provider": provider, "model": model})
	m := p.WaitFor("context preview", func(m Message) bool { return m.ID == "prev" })
	var response struct{ Preview proto.ContextPreview }
	if json.Unmarshal([]byte(m.Raw), &response) != nil || response.Preview.Revision == "" {
		t.Fatal(m.Raw)
	}
	return response.Preview
}

func TestEditedChatHandoffReturnsToTheOriginalSession(t *testing.T) {
	h, _, term, id := chatClaude(t, func(h *Harness) { h.resume = true })
	p := h.Owner(proto.CapContext, proto.CapDelivery)
	sendsOnce(p, "start", id, "initial request")
	p.WaitAll("first reply", streamOf(id, "result", ""), statusOf(id, "done"), deliveryOf("start", "started"))
	send := func(provider, model, request, text, body string, preview proto.ContextPreview) {
		t.Helper()
		msg := map[string]any{"type": "agent.handoff", "agentId": id, "id": request, "provider": provider, "model": model, "text": text, "contextText": body, "revision": preview.Revision}
		p.Send(msg)
		delivered, echo, done := false, false, false
		p.WaitWithin(45*time.Second, "handoff", func(m Message) bool {
			if m.Type == "error" || deliveryOf(request, "failed")(m) {
				t.Fatal(m.Raw)
			}
			if m.Type == "agent.update" && m.Agent.ID == id && m.Agent.TerminalID != term {
				t.Fatalf("changed terminal: %s", m.Raw)
			}
			if streamOf(id, "user", text)(m) {
				echo = true
				if !strings.Contains(m.Raw, "\"handoff\"") {
					t.Fatal(m.Raw)
				}
			}
			if deliveryOf(request, "started")(m) {
				delivered = true
			}
			if streamOf(id, "result", "")(m) && echo {
				done = true
			}
			return done && delivered
		})
		p.Send(msg)
		p.WaitFor("idempotent receipt", deliveryOf(request, "started"))
	}
	preview := previewChat(t, p, id, "codex", "gpt-5")
	if !strings.Contains(preview.Context, "initial request") || preview.Resume {
		t.Fatal(preview)
	}
	send("codex", "gpt-5", "first", "next action", "edited only", preview)
	items := timelineOf(p, id)
	if count(items, "user initial request") != 1 || count(items, "user next action") != 1 || !strings.Contains(strings.Join(items, " "), "edited only") {
		t.Fatal(items)
	}
	h.Restart()
	p = h.Owner(proto.CapContext, proto.CapDelivery)
	p.WaitFor("the same session restored", func(m Message) bool {
		if m.Type == "agent.list" && len(m.Agents) == 1 {
			return m.Agents[0].ID == id && m.Agents[0].Restore == "resumed"
		}
		return m.Type == "agent.update" && m.Agent.ID == id && m.Agent.Restore == "resumed"
	})
	back := previewChat(t, p, id, "claude", "opus")
	if !back.Resume || strings.Contains(back.Context, "initial request") || !strings.Contains(back.Context, "next action") {
		t.Fatal(back)
	}
	send("claude", "opus", "second", "return here", "", back)
	items = timelineOf(p, id)
	if count(items, "user initial request") != 1 || count(items, "user next action") != 1 || count(items, "user return here") != 1 || count(items, "assistant echo: return here") != 1 {
		t.Fatal(items)
	}
	again := previewChat(t, p, id, "codex", "gpt-5")
	if !again.Resume || strings.Contains(again.Context, "next action") || !strings.Contains(again.Context, "return here") {
		t.Fatal(again)
	}
	send("codex", "gpt-5", "third", "back again", again.Context, again)
}

func TestChangedContextNeverSendsTheDraftToEitherProvider(t *testing.T) {
	h, phone, _, id := chatClaude(t)
	phone.Prompt(id, "first")
	phone.WaitAll("ready", streamOf(id, "result", ""), statusOf(id, "done"))
	p := h.Owner(proto.CapContext, proto.CapDelivery)
	old := previewChat(t, p, id, "codex", "")
	other := h.Owner(proto.CapDelivery)
	sendsOnce(other, "other", id, "new information")
	other.WaitAll("updated", deliveryOf("other", "started"), streamOf(id, "user", "new information"), streamOf(id, "result", ""), statusOf(id, "done"))
	p.Send(map[string]any{"type": "agent.handoff", "id": "stale", "agentId": id, "provider": "codex", "model": "", "text": "do not run", "revision": old.Revision, "contextText": "manual changes"})
	refused := p.WaitFor("stale context refused", deliveryOf("stale", "failed"))
	if !strings.Contains(refused.Raw, "Context changed") {
		t.Fatal(refused.Raw)
	}
	next := previewChat(t, p, id, "codex", "")
	if next.Revision == old.Revision || !strings.Contains(next.Context, "new information") || strings.Contains(next.Context, "do not run") {
		t.Fatal(next)
	}
}

func TestMissingNativeHistoryRestoresTheSourceBeforeOfferingFullContext(t *testing.T) {
	h, _, _, id := chatCodex(t, nil)
	p := h.Owner(proto.CapContext, proto.CapDelivery)
	sendsOnce(p, "start", id, "codex start")
	p.WaitAll("ready", streamOf(id, "result", ""), statusOf(id, "done"), deliveryOf("start", "started"))
	preview := previewChat(t, p, id, "claude", "opus")
	p.Send(map[string]any{"type": "agent.handoff", "id": "to-claude", "agentId": id, "provider": "claude", "model": "opus", "text": "continue here", "revision": preview.Revision, "contextText": "a corrected detail"})
	p.WaitAll("new Claude", deliveryOf("to-claude", "started"), streamOf(id, "user", "continue here"), streamOf(id, "result", ""))
	back := previewChat(t, p, id, "codex", "gpt-5")
	if !back.Resume {
		t.Fatal(back)
	}
	if err := os.Rename(filepath.Join(h.Home, ".codex-fake"), filepath.Join(h.Home, "unavailable")); err != nil {
		t.Fatal(err)
	}
	p.Send(map[string]any{"type": "agent.handoff", "id": "no-history", "agentId": id, "provider": "codex", "model": "gpt-5", "text": "not sent", "revision": back.Revision, "contextText": back.Context})
	failed := p.WaitWithin(45*time.Second, "failed resume", deliveryOf("no-history", "failed"))
	if !strings.Contains(failed.Raw, "Original session restored") {
		t.Fatal(failed.Raw)
	}
	next := previewChat(t, p, id, "codex", "gpt-5")
	if next.Resume || !strings.Contains(next.Context, "codex start") || strings.Contains(next.Context, "not sent") {
		t.Fatal(next)
	}
	p.Prompt(id, "still here")
	p.WaitStream(id, "assistant", "echo: still here")
}

// Run each actual chat transport through its CLI test double, including two
// returns after visiting other providers. Full access is limited to the fakes.
func TestHandoffAcrossChatProviders(t *testing.T) {
	h, _, term, id := chatCodex(t, map[string]any{"access": "full"})
	p := h.Owner(proto.CapContext, proto.CapDelivery)
	sendsOnce(p, "start", id, "first message")
	p.WaitAll("first turn", deliveryOf("start", "started"), streamOf(id, "result", ""), statusOf(id, "done"))
	seen := map[string]bool{"codex": true}
	for i, provider := range []string{"opencode", "claude", "cursor", "grok", "hermes", "fx", "antigravity", "copilot", "kimi", "cline", "vibe", "pi", "omp", "codex", "opencode", "pi", "claude"} {
		t.Log("switching to", provider)
		prev := previewChat(t, p, id, provider, "")
		if prev.Resume != seen[provider] {
			t.Fatalf("unexpected resume=%v for %s", prev.Resume, provider)
		}
		seen[provider] = true
		key := fmt.Sprintf("step-%d", i)
		p.Send(map[string]any{"type": "agent.handoff", "agentId": id, "id": key, "provider": provider, "model": "", "text": key, "revision": prev.Revision, "contextText": "revised history"})
		var delivered, user, result, done, working bool
		p.WaitWithin(45*time.Second, provider, func(m Message) bool {
			if m.Type == "error" || deliveryOf(key, "failed")(m) {
				t.Fatal(m.Raw)
			}
			if m.Type == "agent.update" && m.Agent.ID == id && m.Agent.TerminalID != term {
				t.Fatal("new terminal", m.Raw)
			}
			working = working || statusOf(id, "working")(m)
			done = done || working && statusOf(id, "done")(m)
			delivered = delivered || deliveryOf(key, "started")(m)
			user = user || streamOf(id, "user", key)(m)
			result = result || streamOf(id, "result", "")(m)
			return delivered && user && result && done
		})
		items := timelineOf(p, id)
		if count(items, "user first message") != 1 || count(items, "user "+key) != 1 {
			t.Fatalf("history on %s: %q", provider, items)
		}
	}
}

func TestHandoffDoesNotRaiseAccessForAProviderWithoutApprovals(t *testing.T) {
	h, _, _, id := chatCodex(t, nil)
	p := h.Owner(proto.CapContext, proto.CapDelivery)
	p.Send(map[string]any{"type": "agent.handoff.preview", "agentId": id, "id": "restricted", "provider": "pi", "model": ""})
	m := p.WaitFor("access refusal", func(m Message) bool { return m.ID == "restricted" })
	if m.Type != "error" || !strings.Contains(m.Message, "Full access") {
		t.Fatal(m.Raw)
	}
}

// switchChat sends exactly the edited history, even when the user cleared it.
func switchChat(t *testing.T, p *Phone, id, provider, model, text string) {
	t.Helper()
	v := previewChat(t, p, id, provider, model)
	p.Send(map[string]any{"type": "agent.handoff", "id": text, "agentId": id, "provider": provider, "model": model, "text": text, "contextText": "", "revision": v.Revision})
	p.WaitAll("handoff to "+provider, deliveryOf(text, "started"), streamOf(id, "user", text), streamOf(id, "result", ""), statusOf(id, "done"), recorded(id))
}

func TestRewindAfterHandoffKeepsOnlyTheDestinationHistory(t *testing.T) {
	for _, provider := range []string{"opencode", "codex"} {
		t.Run(provider, func(t *testing.T) {
			h, _, _, id := chatClaude(t, func(h *Harness) { h.resume = true })
			p := h.Owner(proto.CapContext, proto.CapDelivery, proto.CapCheckpoints)
			sendsOnce(p, "start", id, "Claude-only detail")
			p.WaitAll("Claude", deliveryOf("start", "started"), statusOf(id, "done"), recorded(id))
			switchChat(t, p, id, provider, "", "public detail")
			sendsOnce(p, "later", id, "later")
			p.WaitAll("later", deliveryOf("later", "started"), statusOf(id, "done"), recorded(id))
			turns := turnsOf(t, p, id)
			if len(turns) != 3 {
				t.Fatalf("turns: %+v", turns)
			}
			if !previewChat(t, p, id, "claude", "").Resume {
				t.Fatal("no Claude session before rewind")
			}
			if got := rewind(t, p, id, turns[2].ItemSeq, false); got.Prompt != "later" {
				t.Fatalf("rewound %+v", got)
			}
			if provider == "opencode" {
				sendsOnce(p, "history", id, "history")
				p.WaitAll("history done", statusOf(id, "done"), recorded(id))
				if items := timelineOf(p, id); count(items, "assistant echo: public detail") != 2 {
					t.Errorf("expected the reply and the history to contain only the public prompt: %q", items)
				}
			}
			check := func(p *Phone) {
				t.Helper()
				v := previewChat(t, p, id, "claude", "")
				if !v.Resume || strings.Contains(v.Context, "Claude-only detail") || strings.Contains(v.Context, "later") || !strings.Contains(v.Context, "public detail") {
					t.Errorf("Claude preview: %+v", v)
				}
			}
			check(p)
			h.Restart()
			p = h.Owner(proto.CapContext, proto.CapDelivery)
			p.WaitFor("restored chat", func(m Message) bool {
				if m.Type == "agent.list" && len(m.Agents) == 1 {
					return m.Agents[0].ID == id && m.Agents[0].Restore == "resumed"
				}
				return m.Type == "agent.update" && m.Agent.ID == id && m.Agent.Restore == "resumed"
			})
			check(p)
		})
	}
}

func TestRejectedHandoffSettingsKeepTheSavedConversation(t *testing.T) {
	for _, provider := range []string{"opencode", "hermes"} {
		t.Run(provider, func(t *testing.T) {
			h, _, _, id := chatACP(t, provider, nil)
			p := h.Owner(proto.CapContext, proto.CapDelivery, proto.CapCheckpoints)
			sendsOnce(p, "start", id, "original request")
			p.WaitAll("original request", deliveryOf("start", "started"), statusOf(id, "done"), recorded(id))
			switchChat(t, p, id, "codex", "", "second request")
			model := "unsupported-model"
			if provider == "hermes" {
				startsBadly("reject mode")(h)
				model = ""
			}
			v := previewChat(t, p, id, provider, model)
			if !v.Resume {
				t.Fatal("no saved conversation")
			}
			p.Send(map[string]any{"type": "agent.handoff", "id": "refused", "agentId": id, "provider": provider, "model": model, "text": "must not send", "contextText": "", "revision": v.Revision})
			r := p.WaitWithin(45*time.Second, "rejected setting", func(m Message) bool {
				return deliveryOf("refused", "failed")(m) || deliveryOf("refused", "started")(m) || m.Type == "error"
			})
			if !deliveryOf("refused", "failed")(r) || !strings.Contains(r.Raw, "Original session restored") {
				t.Fatalf("handoff: %s", r.Raw)
			}
			next := previewChat(t, p, id, provider, "fake-model")
			if !next.Resume || strings.Contains(next.Context, "original request") || strings.Contains(next.Context, "must not send") || !strings.Contains(next.Context, "second request") {
				t.Fatalf("retry: %+v", next)
			}
			if provider == "hermes" {
				startsBadly("")(h)
			}
			switchChat(t, p, id, provider, "fake-model", "successful retry")
		})
	}
}
