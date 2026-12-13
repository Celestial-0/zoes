package move

import (
	"os"
	"strings"
	"testing"
)

func TestAMovedTranscriptRewritesPathsButLeavesLookalikes(t *testing.T) {
	line := `{"cwd":"/Users/me/app","file":"/Users/me/app/src/a.rs","other":"/Users/me/app2","dot":"/Users/me/app.old","said":"Fixed in /Users/me/app/src/a.rs."}`
	want := `{"cwd":"/home/dev/w","file":"/home/dev/w/src/a.rs","other":"/Users/me/app2","dot":"/Users/me/app.old","said":"Fixed in /home/dev/w/src/a.rs."}`
	if got := Moved(line, "/Users/me/app", "/home/dev/w"); got != want {
		t.Fatal(got)
	}
}
func TestATranscriptMovesBetweenUnixAndWindowsWithTheDestinationsSeparators(t *testing.T) {
	mac := `{"file":"/Users/me/app/src/a.rs","said":"see /Users/me/app/src/a.rs, then \"/Users/me/app/b\""}`
	win := `{"file":"C:\\Users\\me\\w\\src\\a.rs","said":"see C:\\Users\\me\\w\\src\\a.rs, then \"C:\\Users\\me\\w\\b\""}`
	if got := Moved(mac, "/Users/me/app", Native("C:/Users/me/w")); got != win {
		t.Fatal(got)
	}
	if got := Moved(win, Native("C:/Users/me/w"), "/Users/me/app"); got != mac {
		t.Fatal(got)
	}
}
func TestTranscriptsAreFoundOnlyInProviderAndAccountConversationFolders(t *testing.T) {
	home := t.TempDir()
	h := testHost(t, home)
	for _, file := range []string{".anywhere/accounts/claude/acc1/projects/-x/abc.jsonl", ".zoes/accounts/claude/acc2/projects/-y/def.jsonl", ".codex/sessions/2026/11/21/rollout-x-th1.jsonl", ".anywhere/accounts/claude/acc1/plugins/p/projects/-y/stray.jsonl"} {
		write(t, home+"/"+file, "{}")
	}
	for _, id := range []string{"abc", "def"} {
		if _, err := FindTranscript(h, "claude", id); err != nil {
			t.Fatal(err)
		}
	}
	if x, err := FindTranscript(h, "codex", "th1"); err != nil || x.Rel != "2026/11/21/rollout-x-th1.jsonl" {
		t.Fatal(x, err)
	}
	for _, id := range []string{"a*", "../abc", "stray"} {
		if _, err := FindTranscript(h, "claude", id); err == nil {
			t.Fatal(id)
		}
	}
}
func TestAConversationLongerThanOneFrameArrivesWhole(t *testing.T) {
	home, dest := t.TempDir(), t.TempDir()
	src, dst := testHost(t, home), testHost(t, dest)
	body := strings.Repeat("{\"cwd\":\"/Users/me/app\",\"pad\":\""+strings.Repeat("x", 1000)+"\"}\n", 17000)
	write(t, home+"/.codex/sessions/2026/11/21/rollout-x-th1.jsonl", body)
	tr, err := FindTranscript(src, "codex", "th1")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Carry(src, dst, tr, []string{"/Users/me/app"}, "C:/Users/me/w")
	if err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile(file)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != Moved(body, "/Users/me/app", Native("C:/Users/me/w")) {
		t.Fatal("transcript differs")
	}
}
func TestClaudeNamesAProjectFolderByItsPathWithDashes(t *testing.T) {
	if ClaudeSlug("/Users/me/.anywhere/worktrees/app/feat-x") != "-Users-me--anywhere-worktrees-app-feat-x" || ClaudeSlug(`C:\Users\me\app`) != "C--Users-me-app" {
		t.Fatal("slug")
	}
}

func TestConversationPathsKeepBothTheSymlinkAndItsResolvedFolder(t *testing.T) {
	home := t.TempDir()
	real := home + "/real"
	if err := os.Mkdir(real, 0700); err != nil {
		t.Fatal(err)
	}
	link := home + "/link"
	if err := os.Symlink(real, link); err != nil {
		t.Fatal(err)
	}
	paths := Paths(testHost(t, home), link)
	resolved, err := testHost(t, home).realpath(real)
	if err != nil {
		t.Fatal(err)
	}
	if len(paths) != 2 || paths[0] != link || paths[1] != resolved {
		t.Fatal(paths)
	}
}
func TestAClaudeConversationLandsInTheDestinationsOwnConfigFolder(t *testing.T) {
	home, dest := t.TempDir(), t.TempDir()
	src, dst := testHost(t, home), testHost(t, dest)
	write(t, home+"/.claude/projects/-old/abc.jsonl", `{"cwd":"/old","message":"hello"}`)
	tr, err := FindTranscript(src, "claude", "abc")
	if err != nil {
		t.Fatal(err)
	}
	file, err := Carry(src, dst, tr, []string{"/old"}, "/new")
	if err != nil {
		t.Fatal(err)
	}
	if file != dest+"/.claude/projects/-new/abc.jsonl" {
		t.Fatal(file)
	}
	data, err := os.ReadFile(file)
	if err != nil || !strings.Contains(string(data), `"cwd":"/new"`) {
		t.Fatal(string(data), err)
	}
}

func TestPathNamesWithHTMLCharactersAreStillDataInAConversation(t *testing.T) {
	raw := `{"cwd":"/Users/me/a&b","said":"open /Users/me/a&b/x"}`
	want := `{"cwd":"/home/dev/a<b>","said":"open /home/dev/a<b>/x"}`
	if got := Moved(raw, "/Users/me/a&b", "/home/dev/a<b>"); got != want {
		t.Fatal(got)
	}
	if got := textThere("fix /old/src/a.go", []string{"/old"}, "/new"); got != "fix /new/src/a.go" {
		t.Fatal(got)
	}
}
