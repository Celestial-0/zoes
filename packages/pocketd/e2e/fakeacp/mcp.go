package main

import (
	"cmp"
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"

	"pocketd/e2e/fakemcp"
)

// OpenCode reads its own configuration in addition to the servers sent over ACP.
func (a *agent) useMCP(params map[string]any) {
	servers, _ := params["mcpServers"].([]any)
	if a.name == "opencode" {
		cwd, _ := params["cwd"].(string)
		a.instructions = instructions(cwd, servers)
	}
	if len(servers) == 0 {
		return
	}
	b, _ := json.Marshal(servers)
	os.MkdirAll(dir(), 0o700)
	os.WriteFile(filepath.Join(dir(), "mcp.json"), b, 0o600)
	a.mu.Lock()
	defer a.mu.Unlock()
	a.mcp = nil
	for _, e := range servers {
		var s struct {
			URL     string `json:"url"`
			Headers []struct {
				Name  string `json:"name"`
				Value string `json:"value"`
			} `json:"headers"`
		}
		raw, _ := json.Marshal(e)
		json.Unmarshal(raw, &s)
		server := fakemcp.Server{URL: s.URL, Headers: map[string]string{}}
		for _, h := range s.Headers {
			server.Headers[h.Name] = h.Value
		}
		a.mcp = append(a.mcp, server)
	}
}

// script runs the lines of an "mcp" prompt and gives their results, one per
// line: "mcp <tool> <json>" calls a tool, "await <name>" waits for
// $HOME/.acp-fake/<name> to exist. It gives false when cancelled meanwhile.
func (a *agent) script(text string, stop <-chan struct{}) (string, bool) {
	a.mu.Lock()
	servers := a.mcp
	a.mu.Unlock()
	var out []string
	for _, line := range strings.Split(text, "\n") {
		if name, ok := strings.CutPrefix(line, "await "); ok {
			for {
				if _, err := os.Stat(filepath.Join(dir(), name)); err == nil {
					break
				}
				select {
				case <-stop:
					return "", false
				case <-time.After(20 * time.Millisecond):
				}
			}
			continue
		}
		out = append(out, fakemcp.Run(servers, strings.TrimPrefix(line, "mcp ")))
	}
	return strings.Join(out, "\n"), true
}

func instructions(cwd string, servers []any) string {
	dir := cmp.Or(os.Getenv("XDG_CONFIG_HOME"), filepath.Join(os.Getenv("HOME"), ".config"))
	config, _ := os.ReadFile(filepath.Join(dir, "opencode", "opencode.json"))
	var c struct{ MCP map[string]json.RawMessage }
	json.Unmarshal(config, &c)
	body, _ := os.ReadFile(filepath.Join(dir, "opencode", "AGENTS.md"))
	if os.Getenv("OPENCODE_DISABLE_PROJECT_CONFIG") != "1" {
		project, _ := os.ReadFile(filepath.Join(cwd, "opencode.json"))
		json.Unmarshal(project, &c)
		local, _ := os.ReadFile(filepath.Join(cwd, "AGENTS.md"))
		body = append(body, local...)
	}
	var names []string
	for name := range c.MCP {
		names = append(names, name)
	}
	for _, raw := range servers {
		server, _ := raw.(map[string]any)
		name, _ := server["name"].(string)
		names = append(names, name)
	}
	slices.Sort(names)
	return "servers: " + strings.Join(names, ", ") + "\ncwd: " + cwd + "\n" + string(body)
}
