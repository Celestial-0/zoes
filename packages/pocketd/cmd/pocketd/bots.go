package main

import (
	"context"
	"flag"
	"fmt"
	"io"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/broker"
	"pocketd/internal/config"
	"pocketd/internal/daemon"
	"pocketd/internal/ghapp"
	"pocketd/internal/github"
	"pocketd/internal/gitview"
	"pocketd/internal/orch"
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

// botSession is the bot running in terminal and the repository its run was launched for, as far as
// a github-token request needs it. Only a run that acts on GitHub as the bots' App gets the App token: an
// own-login run signs in as the owner (decision 22), and a terminal with no run record gets nothing. The
// repository is the one recorded on the run at launch, never the checkout's live origin, which the bot can
// repoint (decision 7); a run with none recorded gets no token.
func botSession(agents []proto.AgentSummary, terminal string, runOf func(terminal string) (botstore.Run, bool)) peer.BotSession {
	for _, a := range agents {
		if a.TerminalID != terminal || a.Bot == nil {
			continue
		}
		if r, ok := runOf(terminal); ok && r.Identity == botstore.IdentityApp {
			return peer.BotSession{Bot: true, Repo: r.Repo}
		}
		return peer.BotSession{}
	}
	return peer.BotSession{}
}

// runOfTerminal is the bot run bound to a terminal; false when none is.
func runOfTerminal(s *botstore.Store) func(terminal string) (botstore.Run, bool) {
	return func(terminal string) (botstore.Run, bool) {
		r, err := s.RunOfTerminal(terminal)
		return r, err == nil
	}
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

// keepBotChats has the orchestrator's store keep each bot's Home chats as the bot's history, and takes in the ones
// bound before it did.
func keepBotChats(bots *botstore.Store, chats *orch.Store, sink *orch.Sink, engine *orch.Engine) {
	engine.Asleep = func(session string) bool {
		run, err := bots.RunOfAgent(session)
		if err != nil || run.Kind != botstore.KindChat {
			return false
		}
		b, err := bots.Bot(run.BotID)
		return err == nil && b.Paused
	}
	// A reply in a Home chat may be unread, which only the bot list tells.
	sink.OnSaid = func(session string) {
		if chats.IsHome(session) {
			bots.Touch()
		}
	}
	bots.Homed = func(bot, agent string) {
		if err := chats.MarkHome(agent, bot, time.Now().UnixMilli()); err != nil {
			log.Printf("bots: keeping chat %s of %s: %v", agent, bot, err)
		}
	}
	bots.Dropped = func(bot string) {
		// A deleted bot's runs stay on record, so its sessions still say which tasks were its.
		if agents, err := bots.AgentsOf(bot); err != nil || chats.DropComments(agents) != nil {
			log.Printf("bots: dropping the task comments of %s", bot)
		}
		if err := chats.ForgetBot(bot); err != nil {
			log.Printf("bots: dropping the chats of %s: %v", bot, err)
		}
	}
	all, err := bots.Bots()
	if err != nil {
		log.Printf("bots: %v", err)
		return
	}
	for _, b := range all {
		agents, err := bots.HomeAgents(b.ID)
		if err != nil {
			log.Printf("bots: %v", err)
			continue
		}
		for _, a := range agents {
			if err := chats.AdoptHome(a, b.ID); err != nil {
				log.Printf("bots: %v", err)
			}
		}
	}
	if err := chats.FillLibrary(); err != nil {
		log.Printf("bots: filling the Library: %v", err)
	}
}

// workerPR is the pull request on the branch of session's own worktree; zero when it has none.
func workerPR(chats *orch.Store, gh *github.Service, session string) proto.PRRef {
	s, err := chats.Session(session)
	if err != nil || s == nil || s.Cwd == "" {
		return proto.PRRef{}
	}
	// The task's settle waits for this answer.
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	return openPRRef(gh.Fresh(ctx, s.Cwd))
}

// openPRRef names pr when gh confirmed it and it is open: after a failed ask Fresh may hand back an older answer, and
// a closed or merged pull request is no delivery.
func openPRRef(pr *proto.PR, problem github.Problem) proto.PRRef {
	if pr == nil || problem != "" || pr.State != "OPEN" {
		return proto.PRRef{}
	}
	return github.Ref(pr.URL, pr.Number)
}

func workerDiff(chats *orch.Store, git *gitview.Service, session string) proto.WorkDiff {
	s, err := chats.Session(session)
	if err != nil || s == nil || s.Cwd == "" {
		return proto.WorkDiff{}
	}
	d, err := git.WorkDiff(s.Cwd)
	if err != nil {
		log.Printf("bots: changes of %s: %v", session, err)
	}
	return d
}

func botAsking(store *botstore.Store) func(session string) (broker.Bot, bool) {
	return func(session string) (broker.Bot, bool) {
		run, err := store.RunOfAgent(session)
		if err != nil {
			return broker.Bot{}, false
		}
		b, err := store.Bot(run.BotID)
		return broker.Bot{Name: b.Name, Allow: b.Allow}, err == nil
	}
}
