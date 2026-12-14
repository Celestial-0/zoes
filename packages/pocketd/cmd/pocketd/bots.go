package main

import (
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"

	"pocketd/internal/config"
	"pocketd/internal/daemon"
	"pocketd/internal/ghapp"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

// botsAppKey is the setting that names the bots' GitHub App.
const botsAppKey = "bots.githubApp"

var appID = regexp.MustCompile(`^[0-9]{1,20}$`)

// botsGitHubApp is the request `zoes bots github-app` makes: set an App (its id and the path of its
// private key), or clear it.
type botsGitHubApp struct {
	id, key string
	clear   bool
}

func parseBotsGitHubApp(flags *flag.FlagSet, args []string) (botsGitHubApp, error) {
	var r botsGitHubApp
	flags.StringVar(&r.id, "app-id", "", "")
	flags.StringVar(&r.key, "key", "", "")
	flags.BoolVar(&r.clear, "clear", false, "")
	rest, err := positional(flags, args)
	switch {
	case err != nil, len(rest) > 0:
		return r, errUsage
	case r.clear && (r.id != "" || r.key != ""):
		return r, errUsage
	case !r.clear && (!appID.MatchString(r.id) || r.key == ""):
		return r, errUsage
	}
	return r, nil
}

// botsGitHub is the service that gives Bot sessions the GitHub App's identity. git's credential helper is this
// binary, and each installation's gh config folder sits in pocketd's state.
func botsGitHub(home, exe string, settings *config.Settings, d *daemon.Daemon) *ghapp.Service {
	return &ghapp.Service{
		Dir:     filepath.Join(home, "state", "bots-github"),
		Helper:  "!" + daemon.ShellQuote(exe) + " git-credential",
		AppID:   settings.BotsGitHubApp,
		LoadKey: ghapp.LoadKey,
		Remote: func(cwd string) (string, error) {
			env := d.LoginEnv()
			git, err := terminal.LookPath("git", env)
			if err != nil {
				return "", err
			}
			cmd := exec.Command(git, "-C", cwd, "remote", "get-url", "origin")
			cmd.Env = env
			out, err := cmd.Output()
			return strings.TrimSpace(string(out)), err
		},
	}
}

// botSession is the session running in terminal, as a github-token request reads it: whether it runs as a
// Software house Bot, and the github.com repository its checkout's origin names. repoOf answers for a
// folder. An unknown terminal, and one running no Bot, come back empty, which refuses the request.
func botSession(agents []proto.AgentSummary, terminal string, repoOf func(cwd string) string) peer.BotSession {
	for _, a := range agents {
		if a.TerminalID == terminal && a.Bot != nil {
			return peer.BotSession{Bot: true, Repo: repoOf(a.Cwd)}
		}
	}
	return peer.BotSession{}
}

// originRepo is the github.com repository ("owner/name") a folder's origin names; "" when pocketd can't tell.
func originRepo(s *ghapp.Service) func(cwd string) string {
	return func(cwd string) string {
		url, err := s.Remote(cwd)
		if err != nil {
			return ""
		}
		repo, _ := ghapp.Repo(url)
		return repo
	}
}

// botsGitHubAppCmd sets up the GitHub App bots act as on GitHub: its private key goes into the Keychain,
// where only pocketd reads it, and its id into pocketd's config. --clear puts bots back on the user's login.
func botsGitHubAppCmd(flags *flag.FlagSet, args []string, w io.Writer) error {
	r, err := parseBotsGitHubApp(flags, args)
	if err != nil {
		return err
	}
	if r.clear {
		if err := configSet(config.Sock(), config.Home(), botsAppKey, "", io.Discard); err != nil {
			return err
		}
		if err := ghapp.ClearKey(); err != nil {
			return err
		}
		fmt.Fprintln(w, "Bots act on GitHub as you again, from their next start.")
		return nil
	}
	pem, err := os.ReadFile(r.key)
	if err != nil {
		return err
	}
	key, err := ghapp.ParseKey(pem)
	if err != nil {
		return err
	}
	if err := ghapp.SaveKey(key); err != nil {
		return err
	}
	if err := configSet(config.Sock(), config.Home(), botsAppKey, r.id, io.Discard); err != nil {
		return err
	}
	fmt.Fprintf(w, "Bots act on GitHub as App %s, from their next start, in repositories it is installed on.\n"+
		"The key is in your Keychain now; you can delete %s.\n", r.id, r.key)
	return nil
}
