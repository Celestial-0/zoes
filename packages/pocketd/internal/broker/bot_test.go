package broker

import (
	"context"
	"testing"
	"time"

	"pocketd/internal/hub"
	"pocketd/internal/proto"
)

// scouts is a broker where every session but "x" runs as Scout, which may run "go test*" without asking.
func scouts() (b *Broker, closed chan string) {
	b, closed = New(hub.New()), make(chan string, 4)
	b.Bot = func(session string) (Bot, bool) {
		return Bot{Name: "Scout", Allow: []string{"go test*"}}, session != "x"
	}
	b.OnClose = func(_ proto.PermissionRequest, answer string, _ map[string]string) { closed <- answer }
	return b, closed
}

func shell(agent, command string) proto.PermissionRequest {
	return proto.PermissionRequest{AgentID: agent, ToolName: "Bash", Detail: proto.ToolDetail{Kind: "shell", Command: command},
		Options: []proto.PermissionOption{{ID: "harness-always", Label: "Always"}}}
}

func asks(b *Broker, req proto.PermissionRequest) chan Answer {
	out := make(chan Answer, 1)
	go func() { out <- b.AskFor(context.Background(), req, "", time.Minute) }()
	return out
}

func TestACommandABotRunsWithoutAskingIsAllowedUnseenOnAnyHarness(t *testing.T) {
	b, _ := scouts()
	b.OnAsk = func(req proto.PermissionRequest) { t.Errorf("asked %+v", req) }
	for _, command := range []string{"go test ./...", "/bin/zsh -lc 'go test ./...'"} {
		if a := b.AskFor(context.Background(), shell("w", command), "", time.Second); a.Decision != "allow" {
			t.Errorf("%s: %+v", command, a)
		}
	}
	req := shell("x", "go test ./...")
	req.FromAgentID = "w"
	if a := b.AskFor(context.Background(), req, "", time.Second); a.Decision != "allow" {
		t.Errorf("a worker's ask shown on another chat: %+v", a)
	}
}

func TestABotsAskOffersAlwaysForTheBotInPlaceOfTheHarnesssOwn(t *testing.T) {
	b, _ := scouts()
	for _, c := range []struct {
		name string
		req  proto.PermissionRequest
		want []proto.PermissionOption
	}{
		{"a command", shell("w", "go build ./..."), []proto.PermissionOption{{ID: proto.OptionBotAlways, Label: "Always for Scout"}}},
		{"a command no rule can name", shell("w", "ls *"), nil},
		{"an edit", proto.PermissionRequest{AgentID: "w", ToolName: "Edit", Detail: proto.ToolDetail{Kind: "edit", Path: "/a"}, Options: []proto.PermissionOption{{ID: "s", Label: "Always"}}}, nil},
		{"a session of no bot", shell("x", "go test ./..."), []proto.PermissionOption{{ID: "harness-always", Label: "Always"}}},
	} {
		answer := asks(b, c.req)
		open := waitOpen(t, b, 1)
		if got := open[0].Options; len(got) != len(c.want) || len(got) == 1 && got[0] != c.want[0] {
			t.Errorf("%s: options %+v", c.name, got)
		}
		b.Resolve(open[0].RequestID, Answer{Decision: "deny"})
		<-answer
	}
}

func TestAClosedAskSaysHowItWasAnswered(t *testing.T) {
	b, closed := scouts()
	for _, c := range []struct {
		answer Answer
		want   string
	}{
		{Answer{Decision: "allow"}, proto.AnswerOnce},
		{Answer{Decision: "allow", Option: proto.OptionBotAlways}, proto.AnswerAlways},
		{Answer{Decision: "deny", Option: proto.OptionBotAlways}, proto.AnswerDenied},
	} {
		answer := asks(b, shell("w", "make"))
		b.Resolve(waitOpen(t, b, 1)[0].RequestID, c.answer)
		if got := <-closed; got != c.want {
			t.Errorf("%+v closed as %q, want %q", c.answer, got, c.want)
		}
		<-answer
	}
	answer := asks(b, shell("w", "make"))
	waitOpen(t, b, 1)
	b.DenyAll("w")
	if got, a := <-closed, <-answer; got != proto.AnswerGone || !a.Gone || a.Decision != "deny" {
		t.Errorf("its session ended: closed as %q, answered %+v", got, a)
	}
}
