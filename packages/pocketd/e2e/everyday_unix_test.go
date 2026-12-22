//go:build unix

package e2e

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"syscall"
	"testing"
	"time"

	"pocketd/internal/ops"
)

// What a user does all day, on a whole pocketd: open and close agents in terminals, open a long chat, and restart
// pocketd under open chats.

const lastWords = "the last words of a long chat"

// longChat is a transcript with n turns, each with a call whose result is long, ending in lastWords. E2E_CHAT names a
// real one to copy instead.
func longChat(t *testing.T, n int) []byte {
	t.Helper()
	var out bytes.Buffer
	add := func(line map[string]any) {
		line["timestamp"], line["uuid"] = "2026-12-01T10:00:00.000Z", fmt.Sprintf("u-%d", out.Len())
		b, _ := json.Marshal(line)
		out.Write(append(b, '\n'))
	}
	say := func(role string, content any) map[string]any {
		return map[string]any{"type": role, "message": map[string]any{"role": role, "model": "fake-model", "content": content}}
	}
	if path := os.Getenv("E2E_CHAT"); path != "" {
		raw, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		out.Write(raw[:bytes.LastIndexByte(raw, '\n')+1])
		n = 0
	}
	output := strings.Repeat("a line of what the command printed\n", 300)
	for i := range n {
		id := fmt.Sprintf("call-%d", i)
		add(say("user", fmt.Sprintf("question %d", i)))
		add(say("assistant", []map[string]any{{"type": "tool_use", "id": id, "name": "Bash", "input": map[string]any{"command": "make"}}}))
		result := say("user", []map[string]any{{"type": "tool_result", "tool_use_id": id, "content": output}})
		result["toolUseResult"] = map[string]any{"stdout": output, "stderr": ""}
		add(result)
		add(say("assistant", []map[string]any{{"type": "text", "text": fmt.Sprintf("answer %d", i)}}))
	}
	add(say("user", "one more"))
	add(say("assistant", []map[string]any{{"type": "text", "text": lastWords}}))
	return out.Bytes()
}

// wholeTimeline is every item of the agent's chat as a client pages through it, without the times and places each
// reading of the transcript gives anew.
func wholeTimeline(p *Phone, agent string) []string {
	p.t.Helper()
	p.ws.SetReadLimit(-1)
	var all []string
	for before, n := int64(0), 0; ; n++ {
		id := fmt.Sprintf("whole-%d", n)
		ask := map[string]any{"type": "agent.timeline", "id": id, "agentId": agent, "limit": 500}
		if before > 0 {
			ask["beforeSeq"] = before
		}
		p.Send(ask)
		var page struct {
			Items    []map[string]any `json:"items"`
			HasOlder bool             `json:"hasOlder"`
		}
		json.Unmarshal([]byte(p.WaitFor("a page of the chat", func(m Message) bool { return m.ID == id }).Raw), &page)
		var items []string
		for i, it := range page.Items {
			if seq, _ := it["seq"].(float64); i == 0 {
				before = int64(seq)
			}
			delete(it, "seq")
			delete(it, "ts")
			if call, ok := it["call"].(map[string]any); ok {
				delete(call, "durationMs")
			}
			b, _ := json.Marshal(it)
			items = append(items, string(b))
		}
		all = append(items, all...)
		if !page.HasOlder || len(items) == 0 {
			return all
		}
	}
}

func sum(items []string) string {
	return fmt.Sprintf("%d items %.8x", len(items), sha256.Sum256([]byte(strings.Join(items, "\n"))))
}

func holdsLastWords(items []string) bool {
	return len(items) > 0 && slices.ContainsFunc(items[max(0, len(items)-3):], func(it string) bool { return strings.Contains(it, lastWords) })
}

func TestAgentsOpenedAndClosedInManyTerminalsShowEachTime(t *testing.T) {
	h := Start(t)
	phone := h.Phone()
	const terminals, rounds = 4, 6
	c := h.Ops()
	var ids []string
	for range terminals {
		c.Send(ops.Msg{Op: "spawn", Cmd: "sh", Cwd: h.Home, Env: []string{"PATH=" + filepath.Join(binDir, "fake") + ":/bin:/usr/bin", "PS1=ready$ "}})
		m, err := c.Recv()
		if err != nil || m.Ev != "spawned" {
			t.Fatalf("spawn: %+v %v", m, err)
		}
		ids = append(ids, m.ID)
		h.WaitScreen(m.ID, "ready$")
	}
	var opens, closes []time.Duration
	seen := map[string]bool{}
	for range rounds {
		agents := map[string]string{}
		for _, id := range ids {
			at := time.Now()
			c.Send(ops.Msg{Op: "input", ID: id, Data: []byte("claude\r")})
			a := phone.WaitFor("the agent just opened", func(m Message) bool {
				return m.Type == "agent.update" && m.Agent.TerminalID == id && m.Agent.Attached && !seen[m.Agent.ID]
			}).Agent
			opens = append(opens, time.Since(at))
			seen[a.ID], agents[id] = true, a.ID
		}
		if got := listed(phone); len(got) != terminals {
			t.Fatalf("%d agents run, listed %q", terminals, got)
		}
		for _, id := range ids {
			h.WaitScreen(id, "fake claude ready")
			at := time.Now()
			c.Send(ops.Msg{Op: "input", ID: id, Data: []byte{0x03}})
			phone.WaitStatus(agents[id], "closed")
			closes = append(closes, time.Since(at))
			c.Send(ops.Msg{Op: "input", ID: id, Data: []byte("clear\r")})
		}
		if got := listed(phone); len(got) != 0 {
			t.Fatalf("every agent was closed, still listed %q", got)
		}
	}
	slices.Sort(opens)
	slices.Sort(closes)
	t.Logf("%d opened, median %v, slowest %v", len(opens), opens[len(opens)/2].Round(time.Millisecond), opens[len(opens)-1].Round(time.Millisecond))
	t.Logf("%d closed, median %v, slowest %v", len(closes), closes[len(closes)/2].Round(time.Millisecond), closes[len(closes)-1].Round(time.Millisecond))
	if slowest := max(opens[len(opens)-1], closes[len(closes)-1]); slowest > 3*time.Second {
		t.Fatalf("one took %v to show", slowest)
	}
}

func TestALongChatOpensWholeAndOutlivesRestarts(t *testing.T) {
	h := Start(t, launchReady(""), func(h *Harness) { h.resume = true })
	phone := h.Owner()
	raw := longChat(t, 1500)
	home, _ := filepath.EvalSymlinks(h.Home)
	project := filepath.Join(h.ClaudeDir, "projects", regexp.MustCompile(`[^a-zA-Z0-9]`).ReplaceAllString(home, "-"))
	os.MkdirAll(project, 0o700)
	const session = "11111111-2222-3333-4444-555555555555"
	if err := os.WriteFile(filepath.Join(project, session+".jsonl"), raw, 0o600); err != nil {
		t.Fatal(err)
	}

	at := time.Now()
	term := h.Spawn("claude", "--resume", session)
	chat := phone.WaitFor("the chat's agent", func(m Message) bool {
		return m.Type == "agent.update" && m.Agent.TerminalID == term && m.Agent.ProviderSessionID == session
	}).Agent.ID
	whole := func(p *Phone) (items []string) {
		p.t.Helper()
		h.eventually("the whole chat", func() bool { items = wholeTimeline(p, chat); return holdsLastWords(items) })
		return items
	}
	// Read as it comes: asking for all of it over and over while it opens leaves the client too far behind to keep.
	phone.WaitWithin(30*time.Second, "the chat's last words", func(m Message) bool {
		return m.Type == "agent.stream" && strings.Contains(m.Raw, lastWords)
	})
	first := whole(phone)
	t.Logf("opened %d MB in %v: %s", len(raw)>>20, time.Since(at).Round(time.Millisecond), sum(first))
	if os.Getenv("E2E_CHAT") == "" && len(first) < 3*1500 {
		t.Fatalf("the chat holds %d items", len(first))
	}

	for _, sig := range []os.Signal{syscall.SIGTERM, syscall.SIGKILL} {
		time.Sleep(1200 * time.Millisecond) // A crash keeps what pocketd last saved, up to a second old.
		h.Stop(sig)
		h.up()
		phone = h.Owner()
		sessionsListed(h, phone, chat)
		if again := whole(phone); !slices.Equal(again, first) {
			t.Fatalf("after %v: %s, before %s", sig, sum(again), sum(first))
		}
		t.Logf("the same chat after %v", sig)
	}

	say := "are you there"
	h.eventually("the chat takes a prompt", func() bool {
		phone.Prompt(chat, say)
		return phone.WaitFor("the prompt's answer", func(m Message) bool {
			return m.ID == "prompt-"+say && (m.Type == "ack" || m.Type == "error")
		}).Type == "ack"
	})
	h.eventually("its reply", func() bool { return hasReply(phone, chat, say) })
	if items := wholeTimeline(phone, chat); len(items) < len(first) || !slices.Equal(items[:len(first)], first) {
		t.Fatalf("a prompt changed the chat before it: %s, was %s", sum(items[:min(len(items), len(first))]), sum(first))
	}
}
