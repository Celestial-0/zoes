package bots

import (
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A bot is its folder and its preamble, not a plugin agent: the plugin ships no agents/ folder, so no session can
// start as --agent zoes:<role>.
func TestThePluginShipsNoAgentFiles(t *testing.T) {
	if _, err := fs.Stat(embedded, "plugin/agents"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("plugin/agents: %v, want it gone", err)
	}
}

// The guard's hook matches every tool, so its folder and token-read rules also cover Read, Grep, Glob and MCP tools.
func TestTheGuardRunsBeforeEveryTool(t *testing.T) {
	dir, err := Extract(t.TempDir(), "guard")
	if err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(filepath.Join(dir, hooksFile))
	if err != nil {
		t.Fatal(err)
	}
	var hooks struct {
		Hooks map[string][]struct{ Matcher string }
	}
	if err := json.Unmarshal(raw, &hooks); err != nil {
		t.Fatal(err)
	}
	if pre := hooks.Hooks["PreToolUse"]; len(pre) != 1 || pre[0].Matcher != "*" {
		t.Fatalf("%s", raw)
	}
}

// The hook waits long enough for a slow disk: claude runs the tool unchecked when the hook passes its timeout, so
// the guard keeps a deadline of its own well inside it.
func TestTheGuardHookWaitsThirtySeconds(t *testing.T) {
	dir, err := Extract(t.TempDir(), "guard")
	if err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(filepath.Join(dir, hooksFile))
	if err != nil {
		t.Fatal(err)
	}
	var hooks struct {
		Hooks map[string][]struct{ Hooks []struct{ Timeout int } }
	}
	if err := json.Unmarshal(raw, &hooks); err != nil {
		t.Fatal(err)
	}
	if pre := hooks.Hooks["PreToolUse"]; len(pre) != 1 || len(pre[0].Hooks) != 1 || pre[0].Hooks[0].Timeout != 30 {
		t.Fatalf("%s", raw)
	}
}

// The plugin is named zoes and says it holds the guard.
func TestThePluginDescribesTheGuard(t *testing.T) {
	raw, err := embedded.ReadFile("plugin/.claude-plugin/plugin.json")
	if err != nil {
		t.Fatal(err)
	}
	var m struct{ Name, Description string }
	if err := json.Unmarshal(raw, &m); err != nil {
		t.Fatal(err)
	}
	if m.Name != Plugin || Plugin != "zoes" {
		t.Errorf("plugin named %q, want %q", m.Name, Plugin)
	}
	if !strings.Contains(m.Description, "guard hook") {
		t.Errorf("description %q", m.Description)
	}
}

// The plugin ships no skills: a bot's first run is in its preamble, and its own skills live in its folder.
func TestThePluginShipsNoSkills(t *testing.T) {
	if _, err := fs.Stat(embedded, "plugin/skills"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("plugin/skills: %v, want it gone", err)
	}
}
