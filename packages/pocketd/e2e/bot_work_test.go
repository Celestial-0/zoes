//go:build unix

package e2e

import (
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

func commitFile(t *testing.T, repo, path, text string) {
	t.Helper()
	at := filepath.Join(repo, path)
	if err := os.MkdirAll(filepath.Dir(at), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(at, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, args := range [][]string{{"add", "."}, {"-c", "user.name=e2e", "-c", "user.email=e2e@x", "-c", "commit.gpgsign=false", "commit", "-qm", path}} {
		if out, err := exec.Command("git", append([]string{"-C", repo}, args...)...).CombinedOutput(); err != nil {
			t.Fatalf("git %v: %s", args, out)
		}
	}
}

func workOf(p *Phone, home, title string) proto.Delegation {
	for _, d := range delegationsOf(p, home) {
		if d.Title == title {
			return d
		}
	}
	return proto.Delegation{}
}

// homeItems are the items of kind in the bot's chat as it is stored.
func homeItems(p *Phone, bot, id, kind string) []proto.Item {
	var found []proto.Item
	for _, chat := range botTimeline(p, id, map[string]any{"botId": bot}).Chats {
		for _, it := range chat.Items {
			if it.Kind == kind {
				found = append(found, it)
			}
		}
	}
	return found
}

func answerTo[T any](p *Phone, id string, msg map[string]any) T {
	p.t.Helper()
	msg["id"] = id
	p.Send(msg)
	var r T
	m := p.WaitFor("the reply to "+id, func(m Message) bool { return m.ID == id })
	if m.Type == "error" {
		p.t.Fatalf("%s: %s", id, m.Raw)
	}
	if err := json.Unmarshal([]byte(m.Raw), &r); err != nil {
		p.t.Fatal(err)
	}
	return r
}

// A bot asked to check first holds its worker until its owner says Start, through a restart, and drops it on Not now.
func TestABotsWorkerWaitsForItsOwnersStart(t *testing.T) {
	h := Start(t, launchReady(""), func(h *Harness) { h.resume = true })
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	phone.Send(map[string]any{"type": "bot.update", "id": "ask", "botId": bot, "patch": map[string]any{"newWork": "ask"}})
	waitBot(phone, "the bot asking first", bot, func(b proto.BotInfo) bool { return b.NewWork == "ask" })

	card := func(p *Phone, title string) Message {
		t.Helper()
		return p.WaitFor("the card for "+title, func(m Message) bool {
			return asked(m) && m.Request.AgentID == home && strings.Contains(m.Raw, "Start a worker on “"+title+"”?")
		})
	}
	answer := func(p *Phone, m Message, title, label string) {
		resolve(p, m, map[string]any{"decision": "allow", "answers": map[string]string{"Start a worker on “" + title + "”?": label}})
	}
	phone.Prompt(home, `mcp delegate_task {"task":"await never","title":"Build","project":"`+h.Repo+`"}`)
	first := card(phone, "Build")
	if d := workOf(phone, home, "Build"); d.Status != "queued" || d.QueuedFor != proto.QueuedForStart || d.ChildID != "" {
		t.Fatalf("before Start: %+v", d)
	}
	h.Restart()
	phone = h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	again := card(phone, "Build")
	if again.Request.RequestID == first.Request.RequestID {
		t.Fatal("the card from before the restart is still open")
	}
	answer(phone, again, "Build", "Start")
	h.eventually("the worker at work", func() bool { return workOf(phone, home, "Build").Status == "working" })

	phone.Prompt(home, `mcp delegate_task {"task":"hello","title":"Polish","project":"`+h.Repo+`"}`)
	answer(phone, card(phone, "Polish"), "Polish", "Not now")
	h.eventually("the work dropped", func() bool { return workOf(phone, home, "Polish").Status == "cancelled" })
	if d := workOf(phone, home, "Polish"); d.ChildID != "" || !strings.Contains(d.Error, "not now") {
		t.Fatalf("after Not now: %+v", d)
	}
}

// Always for a command a Claude worker asks to run also lets the bot's Codex worker run it unasked.
func TestACommandAllowedForABotOnClaudeRunsUnaskedOnCodex(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	other := createBot(phone, h, "Other")
	phone.Send(map[string]any{"type": "bot.update", "id": "set", "botId": bot, "patch": map[string]any{"access": "ask", "workers": []string{"claude", "codex"}}})
	waitBot(phone, "the bot asking", bot, func(b proto.BotInfo) bool { return b.Access == "ask" && len(b.Workers) == 2 })

	delegate := func(title, agent, brief string) {
		phone.Prompt(home, `mcp delegate_task {"task":"`+brief+`","title":"`+title+`","target":{"agent":"`+agent+`"},"project":"`+h.Repo+`"}`)
	}
	delegate("On Claude", "claude", "run ls")
	ask := phone.WaitFor("the worker's ask", asked)
	// The ask reaches the phone before the task's row holds it.
	var task proto.Delegation
	h.eventually("the waiting worker's ask", func() bool {
		task = workOf(phone, home, "On Claude")
		return task.Ask != nil
	})
	if task.Ask.RequestID != ask.Request.RequestID || task.Ask.Command != "ls" || task.Ask.AgentID != task.ChildID {
		t.Fatalf("the waiting worker: %+v", task.Ask)
	}
	if !strings.Contains(ask.Raw, `"options":[{"id":"bot-always","label":"Always for Scout"}]`) {
		t.Fatalf("ask = %s", ask.Raw)
	}
	resolve(phone, ask, map[string]any{"decision": "allow", "option": proto.OptionBotAlways})
	phone.WaitFor("the notice", func(m Message) bool {
		return m.Type == "bot.notice" && strings.Contains(m.Raw, "Saved to Scout's settings")
	})
	h.eventually("the Claude worker done", func() bool { return workOf(phone, home, "On Claude").Status == "completed" })
	if got := botNow(h, bot).Allow; !slices.Equal(got, []string{"ls"}) {
		t.Fatalf("allowed %q", got)
	}

	if got := botNow(h, other).Allow; len(got) != 0 {
		t.Fatalf("other bot allowed %q", got)
	}
	h.eventually("the worker keeps one receipt", func() bool {
		var items []proto.Item
		if err := json.Unmarshal([]byte(itemsOf(phone, task.ChildID)), &items); err != nil {
			return false
		}
		n := 0
		for _, item := range items {
			if item.Kind == "ask" && item.Ask.RequestID == ask.Request.RequestID {
				if item.Ask.Answer != proto.AnswerAlways || item.Ask.Detail.Command != "ls" {
					return false
				}
				n++
			}
		}
		return n == 1
	})
	if got := homeItems(phone, bot, "no-duplicate", "ask"); len(got) > 0 {
		t.Fatalf("worker approval also on home: %+v", got)
	}

	delegate("On Codex", "codex", "run ls")
	h.eventually("the Codex worker done unasked", func() bool { return workOf(phone, home, "On Codex").Status == "completed" })
	delegate("Another", "codex", "run pwd")
	phone.WaitFor("an ask for another command", func(m Message) bool { return asked(m) && strings.Contains(m.Raw, "pwd") })
}

// A command a Home chat asks for stays in it with its answer.
func TestABotsOwnAskStaysInItsChatWithItsAnswer(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Scout")
	phone.Send(map[string]any{"type": "agent.mode", "id": "mode", "agentId": home, "access": "ask"})
	phone.Prompt(home, "run ls")
	ask := phone.WaitFor("the bot's ask", asked)
	h.eventually("the open ask in the chat", func() bool {
		got := homeItems(phone, bot, "open", "ask")
		return len(got) == 1 && got[0].Ask.RequestID == ask.Request.RequestID && got[0].Ask.Answer == "" && got[0].Ask.Detail.Command == "ls"
	})
	resolve(phone, ask, map[string]any{"decision": "deny"})
	h.eventually("its answer", func() bool {
		got := homeItems(phone, bot, "answered", "ask")
		return len(got) == 1 && got[0].Ask.Answer == proto.AnswerDenied
	})
}

// A hand-off shows in the sender's chat while the other bot works, then its report; the receiver's chat says who sent it.
func TestAHandOffShowsInBothChatsAndReportsBack(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	lead, home := startBot(phone, h, "Lead")
	qa := createBot(phone, h, "QA")
	handed := func(n int) proto.Handoff {
		t.Helper()
		var got []proto.Item
		h.eventually("the hand-off done", func() bool {
			got = homeItems(phone, lead, fmt.Sprint("handed-", n), "handoff")
			return len(got) == n && got[n-1].Handoff.State == proto.HandoffDone
		})
		return *got[n-1].Handoff
	}
	phone.Prompt(home, `mcp delegate_task {"task":"check the form","bot":"QA"}`)
	done := handed(1)
	if done.To != qa || done.Brief != "check the form" || done.StartedAt == 0 {
		t.Fatalf("hand-off = %+v", done)
	}
	h.eventually("the report", func() bool {
		got := homeItems(phone, lead, "report", "report")
		return len(got) == 1 && got[0].Via != nil && got[0].Via.Kind == proto.ViaReport && got[0].Via.From == qa && strings.Contains(got[0].Text, "check the form")
	})
	if got := homeItems(phone, qa, "received", "user"); !slices.ContainsFunc(got, func(it proto.Item) bool {
		return it.Via != nil && it.Via.Kind == proto.ViaHandoff && it.Via.From == lead && it.Via.Brief == "check the form"
	}) {
		t.Fatalf("received %+v", got)
	}

	phone.Prompt(home, `mcp delegate_task {"task":"check it again","bot":"QA"}`)
	second := handed(2)
	if second.TaskID == done.TaskID || second.Brief != "check it again" {
		t.Fatalf("the second hand-off: %+v", second)
	}
}

// The owner stops one worker and checks another's pull request, then merges it from the worker's worktree.
func TestTheOwnerStopsAWorkerAndProvesAndMergesAnothers(t *testing.T) {
	h := Start(t, launchReady(""), fakeGh)
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator, proto.CapGitHub)
	bot, home := startBot(phone, h, "Scout")
	other := createBot(phone, h, "Other")
	phone.Send(map[string]any{"type": "bot.update", "id": "keep", "botId": bot, "patch": map[string]any{"folders": []string{"web"}}})
	waitBot(phone, "the bot's folders", bot, func(b proto.BotInfo) bool { return slices.Equal(b.Folders, []string{"web"}) })

	phone.Prompt(home, `mcp delegate_task {"task":"await never","title":"Stuck","project":"`+h.Repo+`"}`)
	h.eventually("the worker at work", func() bool { return workOf(phone, home, "Stuck").Status == "working" })
	stuck := workOf(phone, home, "Stuck").TaskID
	phone.Send(map[string]any{"type": "bot.worker.stop", "id": "not-its", "botId": other, "taskId": stuck})
	if m := phone.WaitFor("the refusal", func(m Message) bool { return m.ID == "not-its" }); m.Type != "error" {
		t.Fatalf("another bot's worker: %s", m.Raw)
	}
	answerTo[Message](phone, "stop", map[string]any{"type": "bot.worker.stop", "botId": bot, "taskId": stuck})
	h.eventually("the worker stopped", func() bool { return workOf(phone, home, "Stuck").Status == "cancelled" })

	phone.Prompt(home, `mcp delegate_task {"task":"run ls","title":"Look","project":"`+h.Repo+`"}`)
	resolve(phone, phone.WaitFor("the worker's ask", asked), map[string]any{"decision": "allow"})
	h.eventually("the step it took", func() bool {
		d := workOf(phone, home, "Look")
		return d.Status == "completed" && d.Total == 1 && len(d.Steps) == 1 && d.Steps[0] == proto.WorkStep{Text: "ls", State: "done"}
	})

	commitFile(t, h.Repo, "api/a.go", "package api\n")
	phone.Prompt(home, `mcp delegate_task {"task":"put-file api/a.go x","title":"Fix","project":"`+h.Repo+`"}`)
	h.eventually("the worker done", func() bool { return workOf(phone, home, "Fix").Status == "completed" })
	fix := workOf(phone, home, "Fix")
	if fix.Branch == "" || fix.Diff == nil || *fix.Diff != (proto.WorkDiff{Additions: 1, Deletions: 1, Files: 1}) {
		t.Fatalf("the finished worker: %+v", fix)
	}
	p := answerTo[proto.BotProof](phone, "proof", map[string]any{"type": "bot.proof", "botId": bot, "taskId": fix.TaskID})
	if p.Problem != "" || p.PR == nil || p.PR.PRRef != (proto.PRRef{Repo: "acme/site", Number: 7}) || p.PR.Head != fix.Branch || p.PR.Base != "main" || p.Behind != 2 || p.Mergeable == "" || p.Diff == nil || p.Diff.Files != 2 {
		t.Fatalf("proof = %+v", p)
	}
	if len(p.Flags) != 2 || p.Flags[0].Kind != proto.FlagSkippedTest || p.Flags[0].Text != "TestA" || !slices.Equal(p.Flags[1].Paths, []string{"api/a_test.go"}) {
		t.Fatalf("flags = %+v", p.Flags)
	}
	answerTo[Message](phone, "merge", map[string]any{"type": "gh.pr.merge", "tree": p.Tree, "number": 7, "method": "squash"})
	merged, _ := os.ReadFile(filepath.Join(h.Home, "merged"))
	if !strings.Contains(string(merged), "pr merge 7") {
		t.Fatalf("merged %q", merged)
	}
}

// Stopping a worker still held for Start tells the bot, as its tool said it would hear.
func TestTheBotHearsThatItsHeldWorkerWasStopped(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := holding(phone, h, "Build")
	answerTo[Message](phone, "stop", map[string]any{"type": "bot.worker.stop", "botId": bot, "taskId": workOf(phone, home, "Build").TaskID})
	if d := workOf(phone, home, "Build"); d.Status != "cancelled" || !strings.Contains(d.Error, "not now") {
		t.Fatalf("%+v", d)
	}
	phone.WaitFor("the bot told", func(m Message) bool { return strings.Contains(m.Raw, "reached a terminal state") })
}

// A held worker whose chat doesn't come back from a restart is dropped: Start could not start it.
func TestAHeldWorkerEndsWithTheChatThatAskedForIt(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	_, home := holding(phone, h, "Build")
	h.Restart()
	phone = h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	h.eventually("the worker dropped", func() bool { return workOf(phone, home, "Build").Status == "cancelled" })
	if d := workOf(phone, home, "Build"); !strings.Contains(d.Error, "ended before") {
		t.Fatalf("%+v", d)
	}
}

// holding has a bot that asks before new work start one worker, which waits for Start.
func holding(phone *Phone, h *Harness, title string) (bot, home string) {
	bot, home = startBot(phone, h, "Scout")
	phone.Send(map[string]any{"type": "bot.update", "id": "ask", "botId": bot, "patch": map[string]any{"newWork": "ask"}})
	waitBot(phone, "the bot asking first", bot, func(b proto.BotInfo) bool { return b.NewWork == "ask" })
	phone.Prompt(home, `mcp delegate_task {"task":"hello","title":"`+title+`","project":"`+h.Repo+`"}`)
	phone.WaitFor("the card", asked)
	return bot, home
}

// Always for a bot on a linked host is saved on its owner's computer, which keeps its settings; the host refuses it.
func TestAlwaysForABotOnALinkedHostIsSavedOnItsOwnersComputer(t *testing.T) {
	mac, host := linkedHost(t)
	phone, there := mac.Owner(proto.CapBotsV2, proto.CapOrchestrator), host.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot := createBot(phone, mac, "Builder")
	phone.Send(map[string]any{"type": "bot.update", "id": "set", "botId": bot, "patch": map[string]any{"access": "ask"}})
	waitBot(phone, "the bot asking", bot, func(b proto.BotInfo) bool { return b.Access == "ask" })
	home := moveBot(phone, bot, "devbox", func(b proto.BotInfo) bool { return strings.HasPrefix(b.HomeAgentID, "devbox/") }).HomeAgentID
	phone.Prompt(home, "run ls")
	ask := there.WaitFor("the ask on the host", asked)
	always := map[string]any{"type": "permission.resolve", "decision": "allow", "option": proto.OptionBotAlways}

	always["id"], always["requestId"] = "there", ask.Request.RequestID
	there.Send(always)
	if m := there.WaitFor("the host's answer", func(m Message) bool { return m.ID == "there" }); m.Type != "error" || !strings.Contains(m.Raw, "owner's computer") {
		t.Fatalf("on the host: %s", m.Raw)
	}
	mac.eventually("the ask here", func() bool {
		return slices.ContainsFunc(homeItems(phone, bot, "asks", "ask"), func(it proto.Item) bool { return it.Ask.RequestID == "devbox/"+ask.Request.RequestID })
	})
	always["requestId"] = "devbox/" + ask.Request.RequestID
	answerTo[Message](phone, "here", always)
	mac.eventually("the rule saved here", func() bool { return slices.Equal(botNow(mac, bot).Allow, []string{"ls"}) })
	there.WaitFor("the ask closed on the host", func(m Message) bool { return m.Type == "permission.resolved" })
}

func TestOwnerCreatesIdleThreadBeforeStartingWorker(t *testing.T) {
	h := Start(t, launchReady(""))
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator)
	bot, home := startBot(phone, h, "Thread bot")
	phone.Send(map[string]any{"type": "bot.update", "id": "ask", "botId": bot, "patch": map[string]any{"newWork": "ask"}})
	waitBot(phone, "asking before starting", bot, func(b proto.BotInfo) bool { return b.NewWork == "ask" })
	create := map[string]any{"type": "bot.thread", "botId": bot, "agentId": home, "title": "Owner task", "text": "await never", "project": h.Repo, "taskId": "ownertest"}
	var m Message
	create["id"] = "make"
	phone.Send(create)
	phone.WaitAll("thread and Start",
		func(msg Message) bool {
			if msg.ID != "make" {
				return false
			}
			if msg.Type != "ack" {
				t.Fatal(msg.Raw)
			}
			return true
		},
		func(msg Message) bool {
			if !asked(msg) || msg.Request.AgentID != home {
				return false
			}
			m = msg
			return true
		})
	if !strings.Contains(m.Raw, "thread-ownertest") {
		t.Fatal(m.Raw)
	}
	answerTo[Message](phone, "again", create)
	if ds := delegationsOf(phone, home); len(ds) != 1 || ds[0].ChildID != "" || ds[0].QueuedFor != proto.QueuedForStart {
		t.Fatalf("before Start: %+v", ds)
	}
	resolve(phone, m, map[string]any{"decision": "allow", "answers": map[string]string{"Start a worker on “Owner task”?": "Start"}})
	h.eventually("single worker", func() bool {
		ds := delegationsOf(phone, home)
		return len(ds) == 1 && ds[0].Status == "working" && ds[0].ChildID != ""
	})
}

func TestWorkerMergeIsBoundToTheReviewedCommitAndProof(t *testing.T) {
	h := Start(t, launchReady(""), fakeGh)
	phone := h.Owner(proto.CapBotsV2, proto.CapOrchestrator, proto.CapGitHub)
	bot, home := startBot(phone, h, "Scout")
	phone.Prompt(home, `mcp delegate_task {"task":"open it","title":"Fix","project":"`+h.Repo+`"}`)
	h.eventually("the worker done", func() bool { return workOf(phone, home, "Fix").Status == "completed" })
	task := workOf(phone, home, "Fix").TaskID
	proof := func(id string) proto.BotProof {
		return answerTo[proto.BotProof](phone, id, map[string]any{"type": "bot.proof", "botId": bot, "taskId": task})
	}
	first := proof("first")
	if first.Commit != "abc" || first.Gate != "ready" || first.Revision == "" || len(first.Patches) != 2 || first.Patches[0].Name != "api/a_test.go" {
		t.Fatalf("proof: %+v", first)
	}
	merge := func(id, revision string) Message {
		phone.Send(map[string]any{"id": id, "type": "gh.pr.merge", "tree": first.Tree, "number": 7, "method": "squash", "botId": bot, "taskId": task, "revision": revision})
		return phone.WaitFor(id, func(m Message) bool { return m.ID == id })
	}
	gh := filepath.Join(h.Home, "bin", "gh")
	script, err := os.ReadFile(gh)
	if err != nil {
		t.Fatal(err)
	}
	swap := func(script string) {
		if err := os.WriteFile(gh, []byte(script), 0755); err != nil {
			t.Fatal(err)
		}
	}
	changed := strings.ReplaceAll(string(script), "abc", "def")
	changed = strings.Replace(changed, `*/pulls/7*)`, `*PUT*) echo "$*" >> "`+h.Home+`/merged"; echo '{"merged":true}' ;;
*/pulls/7*)`, 1)
	swap(changed)
	if m := merge("stale", first.Revision); m.Type != "error" {
		t.Fatal(m.Raw)
	}
	if _, e := os.Stat(filepath.Join(h.Home, "merged")); !os.IsNotExist(e) {
		t.Fatal("merged a different revision")
	}
	swap(strings.Replace(changed, "MERGEABLE", "CONFLICTING", 1))
	conflict := proof("conflict")
	if conflict.Gate != "conflicts" || merge("blocked", conflict.Revision).Type != "error" {
		t.Fatal("allowed a conflicting PR")
	}
	swap(strings.Replace(changed, "MERGEABLE", "UNKNOWN", 1))
	if m := merge("unverified", proof("checking").Revision); m.Type != "error" {
		t.Fatal("allowed an unverified PR")
	}
	swap(strings.Replace(changed, `{"merged":true}`, `{"merged":false}`, 1))
	if m := merge("queued", proof("queueproof").Revision); m.Type != "error" || proof("unmerged").Merged {
		t.Fatal("saved a result without confirmation")
	}
	swap(changed)
	next := proof("next")
	if m := merge("reviewed", next.Revision); m.Type != "ack" {
		t.Fatal(m.Raw)
	}
	if body, e := os.ReadFile(filepath.Join(h.Home, "merged")); e != nil || !strings.Contains(string(body), "repos/acme/site/pulls/7/merge -f merge_method=squash -f sha=def") {
		t.Fatalf("merge: %s %v", body, e)
	}
	if !proof("last").Merged {
		t.Fatal("missing merge receipt")
	}
}
