package acp

import (
	"encoding/json"
	"maps"
	"os"
	"path/filepath"
	"slices"

	"pocketd/internal/atomicfile"
	"pocketd/internal/botstore"
	"pocketd/internal/providers"
)

type Bot struct {
	Dir, Instructions string
	Folders           []string
	Connectors        map[string]botstore.ConnectorConfig
}

type capabilities struct {
	MCP     struct{ HTTP, SSE bool }                                `json:"mcpCapabilities"`
	Session struct{ SystemPrompt, AdditionalDirectories *struct{} } `json:"sessionCapabilities"`
	Meta    struct {
		Antigravity struct{ SystemPrompt struct{ Append bool } }
	} `json:"_meta"`
}

func (s *Session) sessionParams(init json.RawMessage, cwd string) (map[string]any, error) {
	var r struct{ AgentCapabilities capabilities }
	json.Unmarshal(init, &r)
	caps := r.AgentCapabilities
	servers := []any{}
	if s.MCP != nil && caps.MCP.HTTP {
		servers = s.MCP()
	}
	params := map[string]any{"cwd": cwd, "mcpServers": servers}
	if s.Bot == nil {
		return params, nil
	}
	if !caps.MCP.HTTP {
		s.notice(s.name + " cannot connect to Zoes over HTTP. Bot tools and hand-offs are unavailable.")
	}
	params["mcpServers"] = caps.servers(servers, s.Bot.Connectors)
	// OpenCode ignores project config for bots and reads the private home's
	// AGENTS.md. Other agents can load the project's MCP servers from cwd.
	b := s.Bot
	dir := b.Dir
	if s.provider == providers.OpenCode.ID {
		dir = filepath.Join(dir, ".config", "opencode")
	} else {
		params["cwd"] = dir
	}
	folders := b.Folders
	if caps.Session.AdditionalDirectories != nil {
		if params["cwd"] != cwd && !slices.Contains(folders, cwd) {
			folders = append(slices.Clone(folders), cwd)
		}
		params["additionalDirectories"] = folders
	}
	switch {
	case caps.Session.SystemPrompt != nil:
		params["systemPrompt"] = map[string]any{"mode": "append", "content": []map[string]string{{"type": "text", "text": b.Instructions}}}
	case caps.Meta.Antigravity.SystemPrompt.Append:
		params["_meta"] = map[string]any{"antigravity": map[string]any{"systemPrompt": map[string]string{"append": b.Instructions}}}
	default:
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return nil, err
		}
		if err := atomicfile.Write(filepath.Join(dir, "AGENTS.md"), []byte(b.Instructions), 0o600); err != nil {
			return nil, err
		}
	}
	return params, nil
}

func (caps capabilities) servers(servers []any, connectors map[string]botstore.ConnectorConfig) []any {
	for _, name := range slices.Sorted(maps.Keys(connectors)) {
		c := connectors[name]
		switch {
		case c.Command != "":
			servers = append(servers, map[string]any{"name": name, "command": c.Command, "args": append([]string{}, c.Args...), "env": pairs(c.Env)})
		case c.Type == "http" && caps.MCP.HTTP || c.Type == "sse" && caps.MCP.SSE:
			servers = append(servers, map[string]any{"name": name, "type": c.Type, "url": c.URL, "headers": pairs(c.Headers)})
		}
	}
	return servers
}

func pairs(values map[string]string) []map[string]string {
	out := make([]map[string]string, 0, len(values))
	for _, name := range slices.Sorted(maps.Keys(values)) {
		out = append(out, map[string]string{"name": name, "value": values[name]})
	}
	return out
}
