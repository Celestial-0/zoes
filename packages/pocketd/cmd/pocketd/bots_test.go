package main

import (
	"errors"
	"flag"
	"io"
	"os/exec"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/github"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

func parseBotsGitHubAppArgs(args ...string) (botsGitHubApp, error) {
	flags := flag.NewFlagSet("t", flag.ContinueOnError)
	flags.SetOutput(io.Discard)
	return parseBotsGitHubApp(flags, args)
}

func TestSettingTheBotsAppTakesItsIdAndKey(t *testing.T) {
	r, err := parseBotsGitHubAppArgs("--app-id", "123456", "--key", "/tmp/app.pem")
	if want := (botsGitHubApp{id: "123456", key: "/tmp/app.pem"}); err != nil || r != want {
		t.Fatalf("r = %+v, err = %v", r, err)
	}
}

func TestClearingTheBotsAppTakesNothingElse(t *testing.T) {
	r, err := parseBotsGitHubAppArgs("--clear")
	if want := (botsGitHubApp{clear: true}); err != nil || r != want {
		t.Fatalf("r = %+v, err = %v", r, err)
	}
}

func TestTheBotsAppNeedsANumericIdAndAKeyOrClearAlone(t *testing.T) {
	for _, args := range [][]string{
		{},
		{"--app-id", "123456"},
		{"--key", "/tmp/app.pem"},
		{"--app-id", "my-app", "--key", "/tmp/app.pem"},
		{"--clear", "--app-id", "123456"},
		{"--app-id", "123456", "--key", "/tmp/app.pem", "extra"},
	} {
		if _, err := parseBotsGitHubAppArgs(args...); !errors.Is(err, errUsage) {
			t.Errorf("%v: err = %v", args, err)
		}
	}
}

// botRunsIn is runOf over runs, by terminal.
func botRunsIn(runs map[string]botstore.Run) func(string) (botstore.Run, bool) {
	return func(terminal string) (botstore.Run, bool) {
		r, ok := runs[terminal]
		return r, ok
	}
}

func TestBotSessionIsTheBotRunningInTheTerminalAndItsRepository(t *testing.T) {
	agents := []proto.AgentSummary{
		{ID: "a1", TerminalID: "t1", Cwd: "/w/one", Bot: &proto.Bot{Role: "dev", Name: "Dev"}},
		{ID: "a2", TerminalID: "t2", Cwd: "/w/two"},
	}
	runs := botRunsIn(map[string]botstore.Run{"t1": {Identity: botstore.IdentityApp, Repo: "tiny/proxy"}})
	if got := botSession(agents, "t1", runs); got != (peer.BotSession{Bot: true, Repo: "tiny/proxy"}) {
		t.Errorf("the bot's terminal = %+v", got)
	}
	for _, id := range []string{"t2", "t3", ""} {
		if got := botSession(agents, id, runs); got != (peer.BotSession{}) {
			t.Errorf("terminal %q = %+v, want no bot", id, got)
		}
	}
}

// A bot that acts on GitHub as the owner, or whose terminal has no run record, gets no App token.
func TestAnOwnLoginBotsTerminalGetsNoAppToken(t *testing.T) {
	agents := []proto.AgentSummary{{ID: "a1", TerminalID: "t1", Cwd: "/w/one", Bot: &proto.Bot{Role: "dev", Name: "Dev"}}}
	for _, runs := range []map[string]botstore.Run{{"t1": {Identity: botstore.IdentityOwner, Repo: "tiny/proxy"}}, {}} {
		if got := botSession(agents, "t1", botRunsIn(runs)); got != (peer.BotSession{}) {
			t.Errorf("runs %v: %+v, want no bot", runs, got)
		}
	}
}

// Decision 7: a worker's App token covers only the repository its run was launched for. Pointing its checkout's
// origin at another repository afterwards gets it no token for that one, and a run with no recorded repository
// gets none at all.
func TestAWorkerThatRepointsItsOriginGetsNoTokenForAnotherRepository(t *testing.T) {
	wt := t.TempDir()
	git := func(args ...string) {
		if out, err := exec.Command("git", append([]string{"-C", wt}, args...)...).CombinedOutput(); err != nil {
			t.Fatal(string(out))
		}
	}
	git("init", "-q", "-b", "feature")
	git("remote", "add", "origin", "https://github.com/o/r.git")
	agents := []proto.AgentSummary{{ID: "w", TerminalID: "t1", Cwd: wt, Bot: &proto.Bot{Name: "Dev"}}}
	who := peer.Principal{Kind: peer.PTY, Terminal: "t1"}
	launched := botRunsIn(map[string]botstore.Run{"t1": {Kind: botstore.KindWorker, Identity: botstore.IdentityApp, Repo: "o/r"}})
	git("remote", "set-url", "origin", "https://github.com/o/other.git")
	if r := peer.BotToken(who, "o/other", botSession(agents, "t1", launched)); r == nil {
		t.Error("a worker launched for o/r got a token for o/other by repointing its origin")
	}
	if r := peer.BotToken(who, "o/r", botSession(agents, "t1", launched)); r != nil {
		t.Errorf("the worker's own repository: %v", r)
	}
	unrecorded := botRunsIn(map[string]botstore.Run{"t1": {Kind: botstore.KindWorker, Identity: botstore.IdentityApp}})
	if r := peer.BotToken(who, "o/other", botSession(agents, "t1", unrecorded)); r == nil {
		t.Error("a run with no recorded repository got a token for its live origin")
	}
}

func TestAWorkersResultNamesOnlyAPullRequestGhConfirmedOpen(t *testing.T) {
	open := &proto.PR{Number: 7, State: "OPEN", URL: "https://github.com/o/r/pull/7"}
	if got := openPRRef(open, ""); got != (proto.PRRef{Repo: "o/r", Number: 7}) {
		t.Fatalf("an open pull request: %+v", got)
	}
	merged := &proto.PR{Number: 7, State: "MERGED", URL: open.URL}
	for name, got := range map[string]proto.PRRef{
		"none":                  openPRRef(nil, ""),
		"an answer gh failed":   openPRRef(open, github.Failed),
		"a merged pull request": openPRRef(merged, ""),
	} {
		if got != (proto.PRRef{}) {
			t.Errorf("%s: %+v", name, got)
		}
	}
}
