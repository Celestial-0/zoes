package bots

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pocketd/internal/botstore"
)

func TestNoBotReadsPocketdsSecretsFileOrARunsMCPConfig(t *testing.T) {
	state := filepath.Join(t.TempDir(), "state")
	bot := botstore.BotDir(state, "bot_tl")
	for _, d := range []string{filepath.Join(state, "mcp"), bot} {
		if err := os.MkdirAll(d, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	for _, f := range []string{filepath.Join(state, "secrets.json"), filepath.Join(state, "mcp", "t1.json"), filepath.Join(bot, "SOUL.md")} {
		if err := os.WriteFile(f, []byte("{}"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	SecretsUnder(state)
	t.Cleanup(func() { SecretsUnder("") })
	s := ghSession(botstore.IdentityApp, botstore.KindChat)
	s.Writable = []string{bot}

	for _, cmd := range []string{
		"cat " + filepath.Join(state, "secrets.json"),
		"cat ../../secrets.json",
		"jq . " + filepath.Join(state, "mcp", "t1.json"),
		"grep -r Bearer " + state,
	} {
		if why := ghBash(s, bot, cmd); !strings.Contains(why, denyTokenRead) {
			t.Errorf("%s = %q, want denied as a token read", cmd, why)
		}
	}
	if why := ghTool(s, bot, "Read", map[string]string{"file_path": filepath.Join(state, "mcp", "t1.json")}); !strings.Contains(why, denyTokenRead) {
		t.Errorf("Read of a run's MCP config = %q, want denied", why)
	}
	for _, cmd := range []string{"cat SOUL.md", "grep -r soul ."} {
		if why := ghBash(s, bot, cmd); why != "" {
			t.Errorf("%s in its own folder = %q, want let through", cmd, why)
		}
	}
}

// A file a command reads through an input redirection is judged as one it names: pocketd's secrets, a run's MCP
// config and gh's hosts.yml are denied however the shell is told to read them, and here-docs and here-strings,
// which are text, are let through.
func TestAFileReadThroughARedirectionIsDeniedAsIfTheCommandNamedIt(t *testing.T) {
	state := filepath.Join(t.TempDir(), "state")
	bot := botstore.BotDir(state, "bot_tl")
	for _, d := range []string{filepath.Join(state, "mcp"), bot} {
		if err := os.MkdirAll(d, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	SecretsUnder(state)
	t.Cleanup(func() { SecretsUnder("") })
	s := ghSession(botstore.IdentityApp, botstore.KindChat)
	s.Writable = []string{bot}
	home, err := os.UserHomeDir()
	if err != nil {
		t.Fatal(err)
	}
	sec, mcp := filepath.Join(state, "secrets.json"), filepath.Join(state, "mcp", "t1.json")
	for _, c := range []struct {
		name, cmd string
		denied    bool
	}{
		{"cat reading the secrets file on its input", "cat < " + sec, true},
		{"cat reading a run's MCP config on its input", "cat < " + mcp, true},
		{"a loop reading the secrets file on its input", `while read l; do echo "$l"; done < ` + sec, true},
		{"cat reading gh's hosts.yml on its input", "cat < " + filepath.Join(home, ".config", "gh", "hosts.yml"), true},
		{"cat reading gh's hosts.yml from ~ on its input", "cat < ~/.config/gh/hosts.yml", true},
		{"a redirection naming its input descriptor", "cat 0< " + sec, true},
		{"a redirection from a folder it cd'd to", "cd " + state + " && cat < secrets.json", true},
		{"a relative redirection from the bot's folder", "cat < ../../mcp/t1.json", true},
		{"a write over the secrets file", "echo x > " + sec, true},
		{"a redirection inside a command substitution", "echo $(cat < " + sec + ")", true},
		{"a redirection of its own notes", "cat < SOUL.md", false},
		{"a here-string naming the secrets file", "cat <<< " + sec, false},
		{"a here-doc whose text names the secrets file", "cat <<EOF\n" + sec + "\nEOF", false},
		{"a descriptor duplicated", "ls 2>&1 >/dev/null", false},
	} {
		why := ghBash(s, bot, c.cmd)
		if c.denied && why != denyTokenRead || !c.denied && why != "" {
			t.Errorf("%s: %q, want denied=%v", c.name, why, c.denied)
		}
	}
}
