package launch

import (
	"path/filepath"
	"regexp"
	"strings"
	"unicode"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/config"
	"pocketd/internal/providers"
	"pocketd/internal/state"
)

var resumeID = regexp.MustCompile(`^[A-Za-z0-9._:-]{1,128}$`)

// Resume is the argv that brings t's Conversation back with the access it
// had. Full comes back as ask unless t.KeepAccess, so a restart never
// re-arms an unattended bypass; state.Outcome reports that. The id follows
// args.Resume. A Bot comes back as the same Bot, from b.
func Resume(t state.Terminal, args config.AgentArgs, b Bots) ([]string, *Failure) {
	l := state.Launch{Access: "ask"}
	if t.Launch != nil {
		l = *t.Launch
	}
	if f := b.bot(t.Provider, t.Chat, l.Bot); f != nil {
		return nil, invalidResume(f.Message)
	}
	if l.Bot != nil {
		run, f := b.restore(l.Bot)
		if f != nil {
			return nil, invalidResume(f.Message)
		}
		if botAdapters[t.Provider].presetSession() {
			t.ConversationID = run.SessionID
		}
		l.Access = botAccess(t.Provider, botstore.Strictest(l.Access, run.EffectiveMode))
	}
	if !resumeID.MatchString(t.ConversationID) {
		return nil, invalidResume("conversation id")
	}
	c := clis[t.Provider]
	if c == nil {
		return nil, invalidResume("provider " + t.Provider)
	}
	if argv, ok := c.chatResume(t, l); ok {
		if l.Bot != nil && t.Provider == providers.Codex.ID {
			argv = append(argv, l.Carried()...)
		}
		return argv, ValidResume(argv)
	}
	argv := append(append([]string{command(t.Provider)}, args.Resume...), t.ConversationID)
	argv = c.resume(t, l, argv)
	if l.Bot != nil {
		flags, f := b.flags(t.Provider, *l.Bot, true)
		if f != nil {
			return nil, invalidResume(f.Message)
		}
		argv = append(argv, flags...)
	}
	if len(args.Resume) == 0 {
		return nil, &Failure{Code: "resume_not_accepted", Message: "This agent has no resume args in Settings"}
	}
	return argv, ValidResume(argv)
}

// ValidResume refuses a resume argv a corrupt or hand-edited state file could
// have bent into more than a plain command on PATH with ordinary arguments.
func ValidResume(argv []string) *Failure {
	total := 0
	for _, a := range argv {
		total += len(a)
		if strings.ContainsRune(a, '\'') || strings.ContainsFunc(a, unicode.IsControl) {
			return invalidResume("quote or control character")
		}
	}
	switch {
	case len(argv) == 0 || argv[0] == "" || !bare(argv[0]):
		return invalidResume("command")
	case len(argv) > 64 || total > 8<<10:
		return invalidResume("too long")
	}
	return nil
}

// bare is whether cmd is a name to look up rather than a file's path, which on Windows
// a backslash or a drive also makes it.
func bare(cmd string) bool {
	return !strings.ContainsAny(cmd, "/"+string(filepath.Separator)) && filepath.VolumeName(cmd) == ""
}

func invalidResume(detail string) *Failure {
	return &Failure{Code: "invalid_resume_argv", Message: "Pocket can't resume this session", Detail: detail}
}

// resumeCmd is how Daemon.Resume runs saved's resume argv in a login shell,
// or the reason it can't. find is where the provider's command is, which
// The config may point away from the bare name the argv starts with.
// account is the env of the managed account saved ran on.
func resumeCmd(saved state.Terminal, args config.AgentArgs, b Bots, shell, exe string, account, mcp []string, find func(provider string) (string, bool)) (string, []string, string) {
	argv, f := Resume(saved, args, b)
	if f != nil {
		return "", nil, f.Code
	}
	path, ok := find(saved.Provider)
	if !ok {
		return "", nil, "resume_not_accepted"
	}
	argv[0] = path
	if saved.Chat {
		argv[0] = serverExe(saved.Provider, path)
		argv = Piped(exe, append(argv, mcp...))
	}
	var bot *bots.Bot
	if saved.Launch != nil {
		bot = saved.Launch.Bot
	}
	return shell, wrap(shell, exe, "", argv, account, b.launchEnv(saved.Provider, bot, saved.LaunchDir)), ""
}
