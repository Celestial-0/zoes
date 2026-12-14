package teams

import (
	"cmp"
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"pocketd/internal/bots"
	"pocketd/internal/gitcmd"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

// Kickoff is a new PM's first prompt, so its chat opens with the PM's greeting.
const Kickoff = "The client just opened this chat. Introduce yourself and ask what they want built."

// PMSpec is the launch of Team t's PM: a claude chat as the PM, in its project's main checkout, at access
// (full when empty: the client hired the team to work without asking; the guard and GitHub hold the lines).
func PMSpec(t proto.Team, access string) proto.LaunchSpec {
	return proto.LaunchSpec{Project: t.Project, Checkout: proto.Checkout{Worktree: t.Project}, Provider: providers.Claude.ID,
		Access: cmp.Or(access, "full"), Prompt: Kickoff, Chat: true, Bot: &bots.Bot{Role: bots.PM, Team: t.ID}}
}

// Scratch makes the folder a Team made with no project works in, as the desktop makes one for a session sent
// with No project: a folder in root, the Scratch folders' root, that is a git repository on main with one
// empty commit. It is named for the Team.
func Scratch(root, team string) (string, error) {
	dir := filepath.Join(root, team)
	if err := os.MkdirAll(root, 0o755); err != nil {
		return "", err
	}
	if err := os.Mkdir(dir, 0o755); err != nil {
		return "", err
	}
	commit := []string{"-c", "user.name=Zoes", "-c", "user.email=zoes@localhost", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "--no-verify", "-m", "Start"}
	// `git init -b` needs git 2.28.
	for _, args := range [][]string{{"init", "-q"}, {"symbolic-ref", "HEAD", "refs/heads/main"}, commit} {
		if out, err := gitcmd.Command(append([]string{"-C", dir}, args...)...).CombinedOutput(); err != nil {
			os.RemoveAll(dir)
			return "", fmt.Errorf("git %s: %w: %s", args[0], err, strings.TrimSpace(string(out)))
		}
	}
	return dir, nil
}
