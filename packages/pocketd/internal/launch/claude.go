package launch

import (
	"errors"
	"log"
	"os"
	"path/filepath"
	"pocketd/internal/machine"
	"slices"
	"strings"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/ghapp"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/secrets"
	"pocketd/internal/state"
)

const badClaudeEffort = "Claude's effort is low, medium, high, xhigh or max"

type claude struct{}

var claudeAccess = map[string][]string{
	"settings": nil,
	"ask":      {"--permission-mode", "default"},
	"edits":    {"--permission-mode", "acceptEdits"},
	"auto":     {"--permission-mode", "auto"},
	"full":     {"--permission-mode", "bypassPermissions"},
}

// allowBypass lets claude take bypassPermissions without starting in it.
const allowBypass = "--allow-dangerously-skip-permissions"

// chatFlags run claude for the chat: stream-json both ways, its asks to use a
// tool as control requests rather than a dialog, Full allowed so the chat
// can switch to it whatever it launched or resumed at, and its text as it
// streams, which the transcript holds only once a block is whole.
var chatFlags = []string{"-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--permission-prompt-tool", "stdio", allowBypass}

// Bots is where a bot's claude finds what it runs as: the plugin pocketd extracted (skills and the guard hook),
// pocketd's state folder, and the store of bots, groups and run records. GitHub is the App env a bot acts in from a
// folder (App mode); Login the host's own gh env (own-login mode), nil for ghapp.OwnerEnv. A nil GitHub leaves
// every App-mode bot with no GitHub credentials, because a bot is never the user.
type Bots struct {
	Plugin, State string // State = <home>/state
	Store         *botstore.Store
	GitHub        func(cwd, bot string) ghapp.Env
	Login         func(cwd string) ghapp.Env
	Repo          func(cwd string) string // the github.com repository cwd's origin names; "" when pocketd can't tell
	Secrets       secrets.Store           // connector secrets (decision 25); nil = no connector gets its secret
}

// appEnv is the App identity for run from cwd. Its first launch records the repository cwd's origin names; a
// later launch (a restore) whose origin names another gets no credentials, so a bot that repointed origin never
// gets a token for another repository (decision 7).
func (bs Bots) appEnv(run botstore.Run, cwd, bot string) ghapp.Env {
	repo := ""
	if bs.Repo != nil {
		repo = bs.Repo(cwd)
	}
	switch {
	case repo == "":
		// ghapp says why: no github.com origin, or one it can't read. The token check refuses a run with no repository.
	case run.Repo == "":
		if err := bs.Store.RecordRepo(run.ID, repo); err != nil {
			return ghapp.NoCreds(bot, "pocketd couldn't record which repository this bot's run is for: "+err.Error())
		}
	case !strings.EqualFold(run.Repo, repo):
		return ghapp.NoCreds(bot, "this bot's run was started for "+run.Repo+", but this folder's origin now names "+repo+
			"; set origin back to "+run.Repo+", or start a new run for "+repo)
	}
	return bs.GitHub(cwd, bot)
}

// env is the env b's run works in from cwd: nothing for a session that is no bot, so it runs as it always has.
// Every run is told its run id, which the guard looks its record up by, and its GitHub identity.
func (bs Bots) env(b *bots.Bot, cwd string) ghapp.Env {
	if b == nil {
		return ghapp.Env{}
	}
	if bs.Store == nil {
		return ghapp.NoCreds(b.Name, "pocketd couldn't find this bot's run")
	}
	run, err := bs.Store.Run(b.Run)
	if err != nil {
		// No ANYWHERE_RUN: the guard fails closed.
		return ghapp.NoCreds(b.Name, "pocketd couldn't find this bot's run")
	}
	var e ghapp.Env
	switch {
	case run.Identity == botstore.IdentityOwner:
		login := bs.Login
		if login == nil {
			login = ghapp.OwnerEnv
		}
		e = login(cwd)
		for _, v := range []string{ghapp.Mode, ghapp.Why} {
			if !slices.Contains(e.Unset, v) {
				e.Unset = append(e.Unset, v)
			}
		}
	case bs.GitHub == nil:
		e = ghapp.NoCreds(b.Name, "pocketd couldn't set up the bots' GitHub identity")
	default:
		e = bs.appEnv(run, cwd, b.Name)
	}
	e.Set = append(e.Set, "ANYWHERE_RUN="+run.ID)
	if !slices.ContainsFunc(e.Set, func(kv string) bool { return strings.HasPrefix(kv, ghapp.IdentityVar+"=") }) {
		e.Set = append(e.Set, ghapp.IdentityVar+"="+run.Identity)
	}
	return e
}

// flags are what b's run adds to its harness's argv on a launch or resume (botAdapter.argv). Before it, the
// bot's and its groups' folders lose any .claude folder, and the run's plugin of approved skills is rebuilt.
func (bs Bots) flags(provider string, b bots.Bot, resume bool) ([]string, *Failure) {
	r, f := bs.botRun(b)
	if f != nil {
		return nil, f
	}
	return botAdapters[provider].argv(r, resume), nil
}

// botRun reads b's run, bot and groups, clears their folders' settings and rebuilds the run's skills plugin.
func (bs Bots) botRun(b bots.Bot) (botRun, *Failure) {
	run, err := bs.Store.Run(b.Run)
	if err != nil {
		return botRun{}, fail("bots_unavailable", "pocketd couldn't find this bot's run")
	}
	bot, err := bs.Store.Bot(run.BotID)
	if err != nil {
		return botRun{}, fail("bots_unavailable", "This bot is gone")
	}
	groups, err := bs.Store.GroupsOf(bot.ID)
	if err != nil {
		return botRun{}, fail("bots_unavailable", "pocketd couldn't read this bot's groups")
	}
	if f := bs.clearSettings(run.ID, bot, groups); f != nil {
		return botRun{}, f
	}
	own, err := skillsPlugin(bs.State, bs.Store, run.ID, bot.ID)
	if err != nil {
		return botRun{}, fail("bots_unavailable", "pocketd couldn't give this bot its skills")
	}
	return botRun{plugin: bs.Plugin, state: bs.State, run: run, bot: bot, groups: groups, skills: own}, nil
}

// clearSettings moves the .claude folder out of the bot's, its files' and its groups' folders before claude gets them with
// --add-dir, on every start and resume: a bot may have written one, and claude would load what it holds unapproved.
func (bs Bots) clearSettings(runID string, bot botstore.Bot, groups []botstore.Group) *Failure {
	files := botstore.FilesDir(bs.State, bot.ID)
	if err := os.MkdirAll(files, 0o700); err != nil {
		return fail("bots_unavailable", "pocketd couldn't make this bot's folder of files")
	}
	dirs := []string{botstore.BotDir(bs.State, bot.ID), files}
	for _, g := range groups {
		dirs = append(dirs, botstore.GroupDir(bs.State, g))
	}
	for _, dir := range dirs {
		moved, err := bs.Store.TrashClaudeSettings(dir)
		if err != nil {
			return fail("bots_unavailable", "pocketd couldn't move the .claude folder out of "+filepath.Base(dir))
		}
		if moved {
			log.Printf("bots: run %s: moved the .claude folder in %s to the trash; a bot's skills come only from its owner", runID, dir)
		}
	}
	return nil
}

// bot refuses a bot on a harness with no bot adapter, one outside the chat on a harness that carries a bot only
// there, and one pocketd has no plugin or store to run.
func (bs Bots) bot(provider string, chat bool, b *bots.Bot) *Failure {
	switch {
	case b == nil:
		return nil
	case botAdapters[provider] == nil:
		return fail("invalid_spec", botsNotYet(provider))
	case botAdapters[provider].chatOnly() && !chat:
		return fail("invalid_spec", providers.Get(provider).Name+" runs a bot only as a chat")
	case bs.Plugin == "" || bs.State == "" || bs.Store == nil:
		return fail("bots_unavailable", "pocketd couldn't set up the bots")
	}
	return nil
}

func (claude) switchEffort(effort string) error {
	if !slices.Contains(providers.Claude.Efforts, effort) {
		return errors.New(badClaudeEffort)
	}
	return nil
}

func (claude) chat(s proto.LaunchSpec) bool { return s.Chat }

func (claude) attaches(proto.LaunchSpec) bool { return true }

// argv names the session after the prompt when there's no Worktree name.
func (c claude) argv(s proto.LaunchSpec, argv []string, name, prompt string) ([]string, bool, *Failure) {
	if s.Effort != "" && !slices.Contains(providers.Claude.Efforts, s.Effort) {
		return nil, false, fail("invalid_spec", badClaudeEffort)
	}
	if s.Plan {
		argv = append(argv, "--permission-mode", "plan")
	} else {
		argv = append(argv, claudeAccess[s.Access]...)
	}
	if c.chat(s) {
		argv = append(argv, chatFlags...)
	} else if s.Access == "full" && !s.Plan {
		argv = append(argv, allowBypass)
	}
	if s.Model != "" {
		argv = append(argv, "--model", s.Model)
	}
	if s.Effort != "" {
		argv = append(argv, "--effort", s.Effort)
	}
	if name == "" {
		name = Slug(prompt)
	}
	if name != "" {
		argv = append(argv, "-n", name)
	}
	return argv, false, nil
}

func (claude) chatResume(state.Terminal, state.Launch) ([]string, bool) { return nil, false }

func (claude) resume(t state.Terminal, l state.Launch, argv []string) []string {
	if i := slices.Index(argv, "--resume"); t.Fresh && i > 0 {
		argv = slices.Clone(argv)
		argv[i] = "--session-id"
	}
	mode := map[string]string{"edits": "acceptEdits", "auto": "auto"}[l.Access]
	if l.Access == "full" && t.KeepAccess {
		mode = "bypassPermissions"
		if !t.Chat {
			argv = append(argv, allowBypass)
		}
	}
	if l.Plan {
		mode = "plan"
	}
	if mode == "" && l.Access != "settings" {
		mode = "default"
	}
	if mode != "" {
		argv = append(argv, "--permission-mode", mode)
	}
	if l.Model != "" {
		argv = append(argv, "--model", l.Model)
	}
	if l.Effort != "" {
		argv = append(argv, "--effort", l.Effort)
	}
	if t.ResumeAt != "" {
		argv = append(argv, "--resume-session-at", t.ResumeAt)
	}
	if t.Chat {
		argv = append(argv, chatFlags...)
	}
	return argv
}

func (claude) untrusted(env []string, dir string) *Failure {
	if trustedAt(env, dir) {
		return nil
	}
	return fail("folder_not_trusted", "Trust this folder in Claude on your "+machine.Word+" first")
}

func (claude) login(exe string) []string { return []string{exe, "auth", "login"} }

func (claude) logout(exe string) []string { return []string{exe, "auth", "logout"} }
