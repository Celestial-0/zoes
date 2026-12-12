package bots

import (
	"fmt"
	"slices"
	"strings"

	"pocketd/internal/botstore"
)

// Seams the GitHub rules (guard_github.go) register into from their init(); each returns a deny reason or "".
var (
	callRules    []func(s Session, c Call) string        // every call, every tool, before tool checks
	commandRules []func(s Session, args []string) string // every simple command the shell parse reaches
)

// reads are the built-in tools a session with no trusted run may still use.
var reads = []string{"Read", "Grep", "Glob", "LS", "NotebookRead"}

// free are the tools Claude Code runs without asking in every mode (https://code.claude.com/docs/en/tools-reference,
// "Permission required: No"), less those that reach outside the session (SendMessage, Cron*, RemoteTrigger). Nothing
// in it changes a file, a repo or another session, and an Agent's subagent meets the guard on its own calls. A tool
// not named here asks, so a tool Claude Code adds later is held until it is judged.
var free = []string{"TodoWrite", "Agent", "Task", "ToolSearch", "AskUserQuestion", "TaskCreate", "TaskGet", "TaskList",
	"TaskUpdate", "TaskStop", "TaskOutput", "EnterPlanMode", "LSP", "ListMcpResourcesTool", "ReadMcpResourceTool"}

// LoadSession checks the record for runID against the hook's session id and the claude process the parent-pid
// walk finds (pid + start time). Any mismatch returns Run nil and Mismatch set; an unknown or unbound run returns
// Run nil with no Mismatch. A run whose bot is gone fails closed too.
func LoadSession(s *botstore.Store, state, runID, sessionID string, claude func() (pid int, started int64, ok bool)) Session {
	out := Session{Git: LocalGit}
	if s == nil || runID == "" {
		return out
	}
	run, err := s.Run(runID)
	if err != nil || run.ClaudePID == 0 {
		return out
	}
	if run.SessionID != sessionID {
		out.Mismatch = fmt.Sprintf("session %s is not run %s's", sessionID, run.ID)
		return out
	}
	pid, started, ok := claude()
	if !ok || pid != run.ClaudePID || started != run.ClaudeStarted {
		out.Mismatch = fmt.Sprintf("the claude this hook runs under (pid %d) is not run %s's", pid, run.ID)
		return out
	}
	bot, err := s.Bot(run.BotID)
	if err != nil {
		return out
	}
	out.Run, out.Bot = &run, &bot
	if root, err := s.Root(run); err == nil {
		out.Unattended = root.Kind == botstore.KindAutomation
	}
	if run.Kind == botstore.KindWorker {
		return out
	}
	out.Writable = []string{botstore.BotDir(state, bot.ID)}
	groups, _ := s.GroupsOf(bot.ID)
	for _, g := range groups {
		out.Writable = append(out.Writable, botstore.GroupDir(state, g))
	}
	out.ReadOnly = []string{botstore.SkillsDir(state, bot.ID)}
	return out
}

// outsideTools denies a built-in tool the run wasn't given; MCP tools are not built-in tools.
func outsideTools(c Call, run botstore.Run) string {
	if run.Tools == nil || strings.HasPrefix(c.Tool, "mcp__") || slices.Contains(run.Tools, c.Tool) {
		return ""
	}
	return "The owner gave this bot only " + strings.Join(run.Tools, ", ") + "; " + c.Tool + " is not one of them."
}

// ranks orders modes from strictest; a hook's permission_mode reads as the access it gives.
var ranks = map[string]int{"ask": 0, "default": 0, "edits": 1, "acceptEdits": 1, "auto": 2, "full": 3, "bypassPermissions": 3}

// looser is whether the hook's mode gives more than the run's effective mode. plan and "" never do.
func looser(hook, effective string) bool {
	h, ok := ranks[hook]
	e, ok2 := ranks[effective]
	return ok && ok2 && h > e
}

// lets is whether claude in mode runs tool without asking.
func lets(mode, tool string) bool {
	switch {
	case ranks[mode] >= ranks["full"], slices.Contains(reads, tool), slices.Contains(free, tool):
		return true
	case ranks[mode] >= ranks["edits"]:
		return slices.Contains(writes, tool)
	}
	return false
}
