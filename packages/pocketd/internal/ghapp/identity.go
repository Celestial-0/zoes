package ghapp

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"pocketd/internal/atomicfile"
)

// Mode is the env var that tells a Bot whom it acts as on GitHub: "app" for the GitHub App the client
// installed, "none" for a Bot with no GitHub credentials at all. A Bot is never the user.
const Mode = "ANYWHERE_BOTS_GITHUB"

// Why is the env var that says why a Bot has no GitHub credentials, so its PM can tell the client.
const Why = "ANYWHERE_BOTS_GITHUB_WHY"

// IdentityVar tells a bot's skills whose GitHub identity it acts as: "app" for the bots' GitHub App (or no
// credentials when there is none), "owner" for the host owner's own gh login under the guard's own-login rules.
const IdentityVar = "ANYWHERE_BOTS_GITHUB_IDENTITY"

// OwnerEnv is a bot that acts on GitHub as the host's owner: the owner's own gh login, as the launch's login
// env already holds it, with no App token and no folder of pocketd's. It only says so, and drops the App mode's
// vars a parent shell may have left. Its type is launch.Bots.Login's.
func OwnerEnv(string) Env {
	return Env{Unset: []string{Mode, Why}, Set: []string{IdentityVar + "=owner"}}
}

// Env is what a Bot's shell changes in its environment before claude starts: Unset first, then Set.
type Env struct{ Unset, Set []string }

// tokenVars are the env vars gh and other tools take a token from before gh's config.
var tokenVars = []string{"GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"}

// nothing is the path git and gh read a config of the user's from: none at all.
const nothing = "/dev/null"

// zshFiles are the files zsh reads from ZDOTDIR; .zshenv is the one every single shell reads, so it is the
// one a token in the user's own .zshenv comes back through.
var zshFiles = []string{".zshenv", ".zprofile", ".zshrc", ".zlogin"}

// author is the commit author of a bot with no App to be: its name, never a person.
func author(name string) (string, string) {
	name = strings.TrimSpace(name)
	if name == "" {
		name = "Bot"
	}
	return name + " (Zoes)", "anywhere-bots@users.noreply.github.com"
}

// NoCreds is a Bot with no GitHub credentials and no folder of its own to be isolated in: no token in its
// env, git and gh read no config (not the user's), and ssh runs nothing. Every Bot pocketd launches has a
// folder (Service.Env), so this is only the floor under a pocketd with no state folder for bots.
func NoCreds(role, why string) Env {
	name, email := author(role)
	return Env{Unset: tokenVars, Set: []string{Mode + "=none", Why + "=" + why, IdentityVar + "=app",
		"GIT_CONFIG_GLOBAL=" + nothing, "GIT_CONFIG_NOSYSTEM=1", "GH_CONFIG_DIR=" + nothing,
		"GIT_SSH_COMMAND=false", "GIT_ASKPASS=false", "GIT_TERMINAL_PROMPT=0", "GIT_AUTHOR_NAME=" + name, "GIT_AUTHOR_EMAIL=" + email,
		"GIT_COMMITTER_NAME=" + name, "GIT_COMMITTER_EMAIL=" + email}}
}

// AppEnv runs a bot's git and gh as the App, out of its own folder dir: git asks helper for its credentials
// for github.com and only it, with the repository's path so the token is that repository's, even for an ssh
// remote, which it rewrites to https; gh reads the token from ghConfig; it commits as "<name> (Zoes)" with
// the App's bot user's email, which GitHub links to the App.
func AppEnv(dir, helper, ghConfig string, app Bot, name string) Env {
	git := [][2]string{
		// An empty helper first drops every helper the user's git config set, such as the Keychain's.
		{"credential.https://github.com.helper", ""},
		{"credential.https://github.com.helper", helper},
		{"credential.https://github.com.useHttpPath", "true"},
		{"url.https://github.com/.insteadOf", "git@github.com:"},
		{"url.https://github.com/.insteadOf", "ssh://git@github.com/"},
	}
	who := app.Login()
	if n := strings.TrimSpace(name); n != "" {
		who = n + " (Zoes)"
	}
	return botEnv(dir, ghConfig, git, who, app.Email(), Mode+"=app", IdentityVar+"=app")
}

// noCredsEnv is AppEnv's opposite out of the same kind of folder: the same isolation from the user's git,
// gh and shell config, and nothing to act on GitHub with, so a push, a PR and a workflow run all fail.
func noCredsEnv(dir, ghConfig, role, why string) Env {
	name, email := author(role)
	return botEnv(dir, ghConfig, nil, name, email, Mode+"=none", Why+"="+why, IdentityVar+"=app")
}

// botEnv is the env of a Bot whose own config folder is dir. Its git reads dir's global config and these
// entries and nothing of the user's, whose insteadOf rewrites, credential helpers and includes would
// otherwise send a push out over the user's own ssh key. Its ssh reaches no host, because a Bot acts on
// GitHub as the App over https or not at all. Its gh reads ghConfig. Its every shell reads dir's zsh files,
// which run the user's own and then drop the tokens they export: claude runs each Bash tool call as a fresh
// `zsh -c`, and zsh reads .zshenv for every shell, so unsetting them once before claude starts is not
// enough.
func botEnv(dir, ghConfig string, git [][2]string, name, email string, mode ...string) Env {
	set := append([]string{}, mode...)
	set = append(set, "GIT_CONFIG_GLOBAL="+filepath.Join(dir, "gitconfig"), "GIT_CONFIG_NOSYSTEM=1")
	if len(git) > 0 {
		set = append(set, "GIT_CONFIG_COUNT="+strconv.Itoa(len(git)))
		for i, kv := range git {
			n := strconv.Itoa(i)
			set = append(set, "GIT_CONFIG_KEY_"+n+"="+kv[0], "GIT_CONFIG_VALUE_"+n+"="+kv[1])
		}
	}
	// git runs GIT_SSH_COMMAND through a shell but execs GIT_ASKPASS as is, so only the first is quoted.
	deny := filepath.Join(dir, "deny")
	set = append(set, "GIT_SSH_COMMAND="+shQuote(deny), "GIT_ASKPASS="+deny, "GIT_TERMINAL_PROMPT=0",
		"GIT_AUTHOR_NAME="+name, "GIT_AUTHOR_EMAIL="+email,
		"GIT_COMMITTER_NAME="+name, "GIT_COMMITTER_EMAIL="+email,
		"GH_CONFIG_DIR="+ghConfig, "ZDOTDIR="+dir)
	return Env{Unset: tokenVars, Set: set}
}

// writeIdentity puts dir's own config in place for env: the global git config a Bot's own git config writes
// land in, the ssh command that refuses every host with why, and the zsh files that put env back after the
// user's own have run. A folder pocketd fails to write leaves the Bot with less, never more: git reads no
// config, gh finds no hosts.yml, ssh cannot start and zsh reads no file of the user's.
func writeIdentity(dir string, env Env, why string) error {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	const header = "# Zoes: a bot's own config, written by pocketd at every launch.\n"
	if _, err := os.Stat(filepath.Join(dir, "gitconfig")); os.IsNotExist(err) {
		if err := atomicfile.Write(filepath.Join(dir, "gitconfig"), []byte(header), 0o600); err != nil {
			return err
		}
	}
	// deny stands in for ssh and for git's password prompt: a Bot signs a push in with the App's token
	// through the credential helper or not at all, so neither may ever run.
	deny := "#!/bin/sh\n" + header +
		"echo 'pocketd: " + why + "' >&2\n" +
		"echo 'pocketd: a bot acts on GitHub as the GitHub App over https, or not at all.' >&2\nexit 255\n"
	if err := atomicfile.Write(filepath.Join(dir, "deny"), []byte(deny), 0o700); err != nil {
		return err
	}
	if err := atomicfile.Write(filepath.Join(dir, "identity.zsh"), []byte(header+script(env)), 0o600); err != nil {
		return err
	}
	for _, name := range zshFiles {
		// The user's own file runs first, so a bot keeps the PATH and the tools of the shell it was
		// launched from, then identity.zsh puts the bot's own GitHub identity back over it.
		f := header + "[ -r \"$HOME/" + name + "\" ] && . \"$HOME/" + name + "\"\n" +
			". " + shQuote(filepath.Join(dir, "identity.zsh")) + "\n"
		if err := atomicfile.Write(filepath.Join(dir, name), []byte(f), 0o600); err != nil {
			return err
		}
	}
	return nil
}

// script is env as the shell lines that apply it: the same unsets and exports the launch preamble runs,
// written where every later shell of the Bot's reads them again.
func script(env Env) string {
	s := ""
	if len(env.Unset) > 0 {
		s = "unset " + strings.Join(env.Unset, " ") + "\n"
	}
	for _, kv := range env.Set {
		k, v, _ := strings.Cut(kv, "=")
		s += "export " + k + "=" + shQuote(v) + "\n"
	}
	return s
}

// shQuote is s as one word for a POSIX shell.
func shQuote(s string) string { return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'" }
