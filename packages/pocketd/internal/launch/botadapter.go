package launch

import (
	"encoding/json"
	"errors"
	"log"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"pocketd/internal/acp"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/daemon"
	"pocketd/internal/ghapp"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

// botRun is a bot run as an adapter reads it: the run, its bot and groups, where pocketd keeps its files, and the
// run's own plugin of approved skills ("" when it has none).
type botRun struct {
	plugin, state string
	run           botstore.Run
	bot           botstore.Bot
	groups        []botstore.Group
	skills        string
}

// folders are the bot's own folder and its groups', in that order.
func folders(state, id string, groups []botstore.Group) []string {
	dirs := []string{botstore.BotDir(state, id)}
	for _, g := range groups {
		dirs = append(dirs, botstore.GroupDir(state, g))
	}
	return dirs
}

// botAdapter turns a bot run into one harness's launch (ADR 0009).
type botAdapter interface {
	// argv is what a launch (resume false) or resume of r adds to the harness's argv.
	argv(r botRun, resume bool) []string
	// guard is how pocketd's guard reaches the harness's runs: proto.GuardHook or proto.GuardAsk.
	guard() string
	// chatOnly says only its chat carries a bot.
	chatOnly() bool
	// presetSession says pocketd picks the run's session id before launch and finds its process by it.
	presetSession() bool
}

var botAdapters = func() map[string]botAdapter {
	adapters := map[string]botAdapter{providers.Claude.ID: claudeBot{}, providers.Codex.ID: rpcBot{}}
	for _, p := range providers.All {
		if p.Transport == providers.ACP {
			adapters[p.ID] = rpcBot{}
		}
	}
	return adapters
}()

// botGuard is how the guard reaches provider's bot runs (ProviderInfo.Bots): "" when it runs no bots yet.
func botGuard(provider string) string {
	if a := botAdapters[provider]; a != nil {
		return a.guard()
	}
	return ""
}

// CanRunBots says provider has a bot adapter.
func CanRunBots(provider string) bool { return botAdapters[provider] != nil }

// ChatOnlyBot says only a chat carries a bot on provider.
func ChatOnlyBot(provider string) bool {
	a := botAdapters[provider]
	return a != nil && a.chatOnly()
}

// botAccess is access capped at ask on a harness whose runs the guard can't reach, so the owner approves every call.
func botAccess(provider, access string) string {
	if a := botAdapters[provider]; a != nil && a.guard() == proto.GuardAsk {
		return botstore.Strictest(access, "ask")
	}
	return access
}

type claudeBot struct{}

// argv: no MCP servers but pocketd's (decision 25), the plugin for skills and the guard, the preamble, the bot's and
// its groups' folders, its tools, and its own approved skills as a second plugin. A new launch runs on the session id the run's record holds.
func (claudeBot) argv(r botRun, resume bool) []string {
	argv := []string{"--strict-mcp-config"}
	if !resume {
		argv = append(argv, "--session-id", r.run.SessionID)
	}
	argv = append(argv, runFlags(r.plugin, r.state, r.run, r.bot, r.groups)...)
	if r.skills != "" {
		argv = append(argv, "--plugin-dir", r.skills)
	}
	return argv
}

func (claudeBot) guard() string { return proto.GuardHook }

func (claudeBot) presetSession() bool { return true }

func (claudeBot) chatOnly() bool { return false }

// runFlags are the flags every launch and resume of run gives claude, in this order.
func runFlags(plugin, st string, run botstore.Run, bot botstore.Bot, groups []botstore.Group) []string {
	argv := []string{"--plugin-dir", plugin, "--append-system-prompt-file", preamblePath(st, run.ID), "--add-dir", botstore.BotDir(st, bot.ID), "--add-dir", botstore.FilesDir(st, bot.ID)}
	for _, g := range groups {
		argv = append(argv, "--add-dir", botstore.GroupDir(st, g))
	}
	if run.Tools != nil {
		argv = append(argv, "--tools", strings.Join(run.Tools, ","))
	}
	if len(bot.DisallowedTools) > 0 {
		argv = append(append(argv, "--disallowedTools"), bot.DisallowedTools...)
	}
	return argv
}

// Codex and ACP take the bot when the chat opens. Neither exposes a pre-tool hook to pocketd.
type rpcBot struct{}

func (rpcBot) argv(botRun, bool) []string { return nil }

// codexThread: the preamble as developer instructions, the bot's and its groups' folders as writable roots, and its
// approved skills as an extra skills root.
func codexThread(r botRun, preamble string) *daemon.CodexBot {
	b := &daemon.CodexBot{Instructions: preamble, Config: map[string]any{
		"sandbox_workspace_write.writable_roots": folders(r.state, r.bot.ID, r.groups),
	}}
	if r.skills != "" {
		b.Skills = []string{filepath.Join(r.skills, "skills")}
	}
	return b
}

func (rpcBot) guard() string { return proto.GuardAsk }

func (rpcBot) presetSession() bool { return false }

func (rpcBot) chatOnly() bool { return true }

// CodexServers are a bot's connectors as codex's thread config names them: mcp_servers.<name>, with HTTP headers as
// http_headers.
func CodexServers(servers map[string]any) map[string]any {
	out := map[string]any{}
	for _, name := range slices.Sorted(maps.Keys(servers)) {
		raw, err := json.Marshal(servers[name])
		if err != nil {
			continue
		}
		var s map[string]any
		if json.Unmarshal(raw, &s) != nil {
			continue
		}
		if h, ok := s["headers"]; ok {
			s["http_headers"] = h
			delete(s, "headers")
		}
		delete(s, "type")
		out["mcp_servers."+name] = s
	}
	return out
}

// botsNotYet is why provider runs no bot.
func botsNotYet(provider string) string {
	name := provider
	if p := providers.Get(provider); p != nil {
		name = p.Name
	}
	return name + " can't run bots yet"
}

// BotCodex is what the bot run in terminal hands its Codex chat (Daemon.BotCodex): its preamble, folders, skills and
// connectors. nil for a terminal that runs no bot. A run pocketd can't read gets no preamble and no servers but
// pocketd's own, never the owner's.
func (l *Launcher) BotCodex(terminal string) *daemon.CodexBot {
	if l.Bots.Store == nil {
		return nil
	}
	runID := ""
	if v, ok := l.botTerms.Load(terminal); ok {
		runID = v.(string)
	} else if run, err := l.Bots.Store.RunOfTerminal(terminal); err == nil {
		runID = run.ID
	} else if errors.Is(err, botstore.ErrUnknown) {
		return nil
	} else {
		log.Printf("bots: the run in %s: %v", terminal, err)
		return &daemon.CodexBot{Config: map[string]any{}}
	}
	b := bots.Bot{Run: runID}
	r, f := l.Bots.botRun(b)
	if f != nil {
		log.Printf("bots: run %s: %s", runID, f.Message)
		return &daemon.CodexBot{Config: map[string]any{}}
	}
	text, err := os.ReadFile(preamblePath(l.Bots.State, runID))
	if err != nil {
		log.Printf("bots: run %s: reading its preamble: %v", runID, err)
	}
	cb := codexThread(r, string(text))
	maps.Copy(cb.Config, CodexServers(l.Bots.Servers(&b)))
	return cb
}

// ACPBotDir tells pipe to start in the run's private home. Agents can read
// MCP config before session/new supplies a working directory.
const ACPBotDir = "ZOES_ACP_BOT_DIR"

func (bs Bots) acpDir(run string) string {
	return filepath.Join(bs.State, "bot-runs", run, "acp")
}

func (bs Bots) launchEnv(provider string, b *bots.Bot, cwd string) ghapp.Env {
	e := bs.env(b, cwd)
	if b != nil && providers.Get(provider).Transport == providers.ACP {
		dir := bs.acpDir(b.Run)
		e.Unset = append(e.Unset, "OPENCODE_CONFIG", "OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR",
			"HERMES_HOME", "CURSOR_CONFIG_DIR", "GROK_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME")
		if provider == providers.OpenCode.ID {
			e.Set = append(e.Set, "OPENCODE_DISABLE_PROJECT_CONFIG=1", "OPENCODE_DISABLE_CLAUDE_CODE=1", `OPENCODE_PERMISSION={"*":"ask"}`)
		}
		e.Set = append(e.Set, ACPBotDir+"="+dir, "HOME="+dir, "USERPROFILE="+dir, "XDG_CONFIG_HOME="+filepath.Join(dir, ".config"))
	}
	return e
}

func (bs Bots) ACP(b *bots.Bot) (*acp.Bot, error) {
	run, err := bs.Store.Run(b.Run)
	if err != nil {
		return nil, err
	}
	groups, err := bs.Store.GroupsOf(run.BotID)
	if err != nil {
		return nil, err
	}
	path := preamblePath(bs.State, run.ID)
	text, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	return &acp.Bot{Dir: bs.acpDir(run.ID), Instructions: string(text), Folders: folders(bs.State, run.BotID, groups), Connectors: bs.connectors(b)}, nil
}
