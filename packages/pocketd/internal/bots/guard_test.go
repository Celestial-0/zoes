package bots

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/statedb/dbtest"
)

func bash(cmd string) json.RawMessage {
	b, _ := json.Marshal(map[string]string{"command": cmd})
	return b
}

func file(path string) json.RawMessage {
	b, _ := json.Marshal(map[string]string{"file_path": path})
	return b
}

// on is a Git whose every folder has branch checked out, but the folders under /main, which have main, and
// whose every folder holds the tags v1 and release/v2.
func on(branch string) Git {
	return Git{
		Branch: func(dir string) string {
			if strings.HasPrefix(dir, "/main") {
				return "main"
			}
			return branch
		},
		Tag: func(_, name string) (bool, bool) {
			return name == "v1" || name == "release/v2", true
		},
	}
}

func TestTheGuardDeniesWhatTheClientDoesAndLetsTheRestThrough(t *testing.T) {
	queries := t.TempDir()
	if err := os.WriteFile(filepath.Join(queries, "merge.graphql"), []byte("mutation { mergePullRequest(input: {}) { clientMutationId } }"), 0o600); err != nil {
		t.Fatal(err)
	}
	onMain, onFeature := on("main"), on("feat/login")
	upstreamMain := Git{Branch: onFeature.Branch, PushesTo: func(string, string) string { return "main" }}
	for _, c := range []struct {
		name, cmd string
		git       Git
		deny      string
	}{
		{"a merge", "gh pr merge 12 --squash", onFeature, denyMerge},
		{"a merge left to happen on its own", "gh pr merge 12 --auto --squash", onFeature, denyMerge},
		{"a merge in another repo", "gh -R o/r pr merge 12", onFeature, denyMerge},
		{"a merge after a check", "gh pr checks 12 && gh pr merge 12", onFeature, denyMerge},
		{"a merge in an if", "if gh pr merge 12 --squash; then echo merged; fi", onFeature, denyMerge},
		{"a merge once the checks pass", "if gh pr checks 12; then gh pr merge 12 --squash; fi", onFeature, denyMerge},
		{"a merge in a loop", "for pr in 12 13; do gh pr merge $pr --squash; done", onFeature, denyMerge},
		{"a merge in braces", "gh pr checks 12 --watch && { gh pr merge 12 --squash; }", onFeature, denyMerge},
		{"a merge through bash -c", `bash -c "gh pr merge 12"`, onFeature, denyMerge},
		{"a merge through bash -lc", `bash -lc "gh pr merge 12 --squash"`, onFeature, denyMerge},
		{"a merge through eval", "eval 'gh pr merge 12'", onFeature, denyMerge},
		{"a merge under timeout", "timeout 600 gh pr merge 12 --squash", onFeature, denyMerge},
		{"a merge under env by its path", "/usr/bin/env gh pr merge 12", onFeature, denyMerge},
		{"a merge by gh's path", "/opt/homebrew/bin/gh pr merge 12", onFeature, denyMerge},
		{"a merge fed by xargs", "gh pr list --json number -q '.[].number' | xargs -n1 gh pr merge --squash", onFeature, denyMerge},
		{"a merge split over two lines", "gh pr \\\n  merge 12 --squash", onFeature, denyMerge},
		{"a merge in a $( )", "echo $(gh pr merge 12)", onFeature, denyMerge},
		{"a merge through an alias", "gh alias set land 'pr merge' && gh land 12", onFeature, denyMerge},
		{"a merge through the API", "gh api -X PUT repos/o/r/pulls/12/merge", onFeature, denyMerge},
		{"a branch merged into main through the API", "gh api -X POST repos/o/r/merges -f base=main -f head=feat/login", onFeature, denyMerge},
		{"a branch merged through the API by its fields", "gh api repos/o/r/merges -f base=main -f head=feat/login", onFeature, denyMerge},
		{"a merge through GraphQL", `gh api graphql -f query='mutation { mergePullRequest(input: {}) { clientMutationId } }'`, onFeature, denyMerge},
		{"a branch merged through GraphQL", `gh api graphql -f query='mutation { mergeBranch(input: {repositoryId: "R_1", base: "main", head: "feat/login"}) { clientMutationId } }'`, onFeature, denyMerge},
		{"a pull request queued through GraphQL", `gh api graphql -f query='mutation { enqueuePullRequest(input: {pullRequestId: "PR_1"}) { clientMutationId } }'`, onFeature, denyMerge},
		{"a merge read from a GraphQL file", "cd " + queries + " && gh api graphql -F query=@merge.graphql -f id=PR_1", onFeature, denyMerge},
		{"a GraphQL file the guard can't open", "gh api graphql -F query=@" + filepath.Join(queries, "gone.graphql"), onFeature, denyUnread},
		{"a GraphQL query in a variable", `gh api graphql -f query="$Q"`, onFeature, denyUnread},
		{"main moved through the refs API", "gh api -X PATCH repos/o/r/git/refs/heads/main -f sha=0123abc -F force=true", onFeature, denyMain},
		{"main moved through GraphQL", `gh api graphql -f query='mutation { updateRef(input: {refId: "R", oid: "0"}) { clientMutationId } }'`, onFeature, denyMain},
		{"a push to main", "git push origin main", onFeature, denyMain},
		{"a push to master by refspec", "git push origin HEAD:refs/heads/master", onFeature, denyMain},
		{"a push of HEAD to main by refspec", "git push origin HEAD:main", onFeature, denyMain},
		{"a forced push to main", "git -C /w push -f origin +feat:main", onFeature, denyMain},
		{"a push to heads/main", "git push origin feat:heads/main", onFeature, denyMain},
		{"a push deleting main", "git push origin :main", onFeature, denyMain},
		{"a push of matching branches", "git push origin :", onFeature, denyMain},
		{"a push of every branch by wildcard", "git push origin 'refs/heads/*:refs/heads/*'", onFeature, denyMain},
		{"a push of every branch by *:*", "git push origin '*:*'", onFeature, denyMain},
		{"a push of every branch", "git push --all origin", onFeature, denyMain},
		{"a push of every branch by --branches", "git push --branches origin", onFeature, denyMain},
		{"a mirror push", "git push --mirror origin", onFeature, denyMain},
		{"a push to main with a redirect against it", "git push -q origin feat:main>/dev/null", onFeature, denyMain},
		{"a push to main with --git-dir apart", "git --git-dir .git push -q origin feat:main", onFeature, denyMain},
		{"a push to main under env with a flag", "env -u FOO git push origin feat:main", onFeature, denyMain},
		{"a push to main under env by its path", "/usr/bin/env git push origin feat:main", onFeature, denyMain},
		{"a push to main by git's path", "/usr/bin/git push origin main", onFeature, denyMain},
		{"a push to main under timeout", "timeout 60 git push origin main", onFeature, denyMain},
		{"a push to main under nice and nohup", "nohup nice -n 5 git push origin main", onFeature, denyMain},
		{"a push to main through bash -lc", "bash -lc 'git push -q origin feat:main'", onFeature, denyMain},
		{"a push to main in an if", "if git diff --quiet; then git push origin main; fi", onFeature, denyMain},
		{"a push to main in braces", "{ git push origin main; }", onFeature, denyMain},
		{"a push to main in a subshell", "(git push origin main)", onFeature, denyMain},
		{"a push to main through eval", "eval 'git push -q origin feat:main'", onFeature, denyMain},
		{"a push whose refspec comes from xargs", "echo feat:main | xargs git push -q origin", onFeature, denyUnread},
		{"a push whose refspec is a variable", "BASE=main; git push origin $BASE", onFeature, denyUnread},
		{"a push with push config on the command line", "git -c push.default=upstream push", onFeature, denyUnread},
		{"a push of the checked out main", "git push", onMain, denyMain},
		{"a push of HEAD on main", "git push -u origin HEAD", onMain, denyMain},
		{"a push of @ on main", "git push origin @", onMain, denyMain},
		{"a push of the branch $( ) names on main", `git push origin "$(git branch --show-current)"`, onMain, denyMain},
		{"a push of the branch rev-parse names on main", "git push origin $(git rev-parse --abbrev-ref HEAD)", onMain, denyMain},
		{"a push after switching to main and merging", "git switch -q main && git merge -q --no-ff feat -m land && git push -q", onFeature, denyMain},
		{"a push after checking main out", "git checkout main && git push origin HEAD", onFeature, denyMain},
		{"a push whose upstream is main", "git push -q", upstreamMain, denyMain},
		{"a push from the main checkout by cd", "cd /main && git push", onFeature, denyMain},
		{"a push of HEAD from the main checkout by cd", "cd /main && git push origin HEAD", onFeature, denyMain},
		{"a push from the main checkout by -C", "git -C /main push", onFeature, denyMain},
		{"a push of HEAD from the main checkout by -C", "git -C /main push -u origin HEAD", onFeature, denyMain},
		{"a push from the main checkout by env --chdir", "env --chdir /main git push", onFeature, denyMain},
		{"a push from the main checkout by env --chdir=", "env --chdir=/main git push", onFeature, denyMain},
		{"a push from the main checkout by env -C", "env -C /main git push", onFeature, denyMain},
		{"a push from a folder env --chdir names that the guard can't read", `env --chdir "$DIR" git push`, onFeature, denyUnread},
		{"a push from the main checkout by --git-dir", "git --git-dir /main/.git push origin HEAD", onFeature, denyMain},
		{"a push from a folder the guard can't follow", `cd "$DIR" && git push`, onFeature, denyUnread},
		{"a push where git can't tell the branch", "git push", on(""), denyUnread},
		{"a production deploy", "gh workflow run deploy-production.yml --ref main", onFeature, denyProduction},
		{"a deploy to production", "gh workflow run deploy.yml -f environment=Production", onFeature, denyProduction},
		{"a deploy with a prod input", "gh workflow run deploy.yml -f environment=prod --ref main", onFeature, denyProduction},
		{"a deploy with a prod input on a branch", "gh workflow run deploy.yml -f environment=prod", onFeature, denyProduction},
		{"a deploy of main", "gh workflow run deploy.yml --ref main", onFeature, denyProduction},
		{"a deploy whose input is a variable", "gh workflow run deploy.yml -f environment=$ENV", onFeature, denyUnread},
		{"a production workflow dispatched through the API", "gh api repos/o/r/actions/workflows/deploy-production.yml/dispatches -f ref=main", onFeature, denyProduction},
		{"a workflow dispatched through the API by POST", "gh api -X POST repos/o/r/actions/workflows/deploy-production.yml/dispatches -f ref=main", onFeature, denyProduction},
		{"a push of every tag", "git push --tags origin", onFeature, denyTag},
		{"a push of the tags a commit carries", "git push --follow-tags origin feat/login", onFeature, denyTag},
		{"a tag pushed by name", "git push origin v1", onFeature, denyTag},
		{"a tag pushed by a name with a slash in it", "git push origin release/v2", onFeature, denyTag},
		{"a tag pushed by its ref", "git push origin refs/tags/v1", onFeature, denyTag},
		{"a tag pushed to a ref under tags", "git push origin HEAD:refs/tags/v1", onFeature, denyTag},
		{"a tag pushed to tags without refs", "git push origin feat/login:tags/v1", onFeature, denyTag},
		{"a tag pushed by the tag form", "git push origin tag v1", onFeature, denyTag},
		{"a tag deleted on the remote", "git push origin :refs/tags/v1", onFeature, denyTag},
		{"a tag pushed through bash -lc", "bash -lc 'git push -q origin v1'", onFeature, denyTag},
		{"a tag pushed with push.followTags on the command line", "git -c push.followTags=true push", onFeature, denyUnread},
		{"a push from a folder where the guard can't tell a tag from a branch", `cd "$DIR" && git push origin v9`, onFeature, denyUnread},
		{"a release created with gh", "gh release create v1 --notes 'Ship it'", onFeature, denyTag},
		{"a release edited with gh", "gh release edit v1 --notes 'Ship it'", onFeature, denyTag},
		{"a file uploaded to a release", "gh release upload v1 ./dist.zip", onFeature, denyTag},
		{"a release deleted with gh", "gh release delete v1 -y", onFeature, denyTag},
		{"a gh release command the guard can't expand", "gh release $VERB v1", onFeature, denyUnread},
		{"a tag created through the refs API", "gh api -X POST repos/o/r/git/refs -f ref=refs/tags/v1 -f sha=0123abc", onFeature, denyTag},
		{"a tag created through the refs API by its fields", "gh api repos/o/r/git/refs -f ref=refs/tags/v1 -f sha=0123abc", onFeature, denyTag},
		{"a tag deleted through the refs API", "gh api -X DELETE repos/o/r/git/refs/tags/v1", onFeature, denyTag},
		{"a tag object created through the API", "gh api -X POST repos/o/r/git/tags -f tag=v1 -f object=0123abc", onFeature, denyTag},
		{"a release created through the API", "gh api -X POST repos/o/r/releases -f tag_name=v1", onFeature, denyTag},
		{"a release edited through the API", "gh api -X PATCH repos/o/r/releases/42 -f draft=false", onFeature, denyTag},
		{"a command the shell can't parse that pushes", "git push origin main 'unclosed", onFeature, denyUnread},
		{"a command the shell can't parse that does nothing guarded", "echo 'unclosed", onFeature, ""},
		{"a push of a branch", "git push -u origin feat/login", onFeature, ""},
		{"a push of the checked out branch", "git push", onFeature, ""},
		{"a push of the branch $( ) names", `git push -u origin "$(git branch --show-current)"`, onFeature, ""},
		{"a push of a new branch made from main", "git switch -c fix && git push -u origin HEAD", onMain, ""},
		{"a push of a branch from the main checkout", "git -C /main push origin feat/x", onFeature, ""},
		{"a push after env --chdir ran something else", "env --chdir /main true && git push", onFeature, ""},
		{"a branch named after main", "git push origin main-fix", onFeature, ""},
		{"a tag made only locally", "git tag v2", onFeature, ""},
		{"an annotated tag made only locally", "git tag -a v2 -m 'Release 2'", onFeature, ""},
		{"the tags listed", "git tag --list 'v*'", onFeature, ""},
		{"a push of a branch whose name starts like a tag", "git push -u origin v1-fix", onFeature, ""},
		{"a release read with gh", "gh release view v1 --json tagName", onFeature, ""},
		{"the releases listed with gh", "gh release list", onFeature, ""},
		{"the releases read through the API", "gh api repos/o/r/releases", onFeature, ""},
		{"a tag read through the refs API", "gh api repos/o/r/git/refs/tags/v1", onFeature, ""},
		{"a staging deploy", "gh workflow run deploy-staging.yml --ref feat/login", onFeature, ""},
		{"a workflow with an input that only looks like prod", "gh workflow run test.yml -f reproduce=1 --ref feat/login", onFeature, ""},
		{"a pull request", "gh pr create --base main --title 'Login'", onFeature, ""},
		{"a PR read through the API", "gh api repos/o/r/pulls/12", onFeature, ""},
		{"main read through the refs API", "gh api repos/o/r/git/refs/heads/main", onFeature, ""},
		{"words about merging", "echo 'gh pr merge is for the client'", onFeature, ""},
		{"a heredoc about merging", "cat > notes.md <<'EOF'\ngh pr merge 12\nEOF", onFeature, ""},
		{"a local merge", "git merge --no-ff feat/login", onMain, ""},
		{"a day's work on a branch", "git apply fix.patch && git commit -am 'Fix the login form' && git push", onFeature, ""},
	} {
		got := Guard(Call{Tool: "Bash", Input: bash(c.cmd), Cwd: "/w", Agent: "zoes:dev"}, bound(c.git))
		if c.deny == denyUnread && !strings.HasPrefix(got, denyUnread) || c.deny != denyUnread && got != c.deny {
			t.Errorf("%s: `%s` got %q, want %q", c.name, c.cmd, got, c.deny)
		}
	}
}

// project is a project as Bots find it: origin, a clone on main holding a commit origin lacks, and a Bot's
// clone on feat whose local main is that commit too, so a push that lands on main moves origin's main.
type project struct{ origin, main, feat string }

var gitEnv = []string{"GIT_AUTHOR_NAME=bot", "GIT_AUTHOR_EMAIL=bot@example.com", "GIT_COMMITTER_NAME=bot",
	"GIT_COMMITTER_EMAIL=bot@example.com", "GIT_CONFIG_GLOBAL=" + os.DevNull, "GIT_CONFIG_NOSYSTEM=1", "GIT_TERMINAL_PROMPT=0"}

func run(t *testing.T, dir, script string) string {
	t.Helper()
	cmd := exec.Command("bash", "-c", script)
	cmd.Dir, cmd.Env = dir, append(os.Environ(), gitEnv...)
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("%s: %v\n%s", script, err, out)
	}
	return strings.TrimSpace(string(out))
}

func newProject(t *testing.T) project {
	t.Helper()
	root := t.TempDir()
	p := project{filepath.Join(root, "origin.git"), filepath.Join(root, "main"), filepath.Join(root, "feat")}
	run(t, root, "git init -q --bare -b main origin.git && git clone -q origin.git main && git clone -q origin.git feat")
	run(t, p.main, "git symbolic-ref HEAD refs/heads/main && git commit -q --allow-empty -m start && git push -q -u origin main")
	run(t, p.main, "git switch -q -c feat && git commit -q --allow-empty -m work && git push -q -u origin feat && git switch -q main && git merge -q --ff-only feat")
	run(t, p.feat, "git fetch -q && git switch -q feat && git branch -f main feat && git branch -q --set-upstream-to=origin/main main")
	return p
}

// Each command really moves origin's main when it runs, and the guard, asking this machine's git as the hook
// does, denies it first.
func TestEveryPushThatMovesMainOnOriginIsDenied(t *testing.T) {
	if _, err := exec.LookPath("bash"); err != nil || runtime.GOOS == "windows" {
		t.Skip("needs bash")
	}
	for _, c := range []struct{ name, where, setup, cmd string }{
		{"a switch to main, a merge and a push", "feat", "", "git switch -q main && git merge -q --no-ff feat -m land && git push -q"},
		{"a push naming no branch whose upstream is main", "feat", "git config push.default upstream && git switch -q -c fix origin/main && git commit -q --allow-empty -m fix", "git push -q"},
		{"a push of matching branches", "feat", "", "git push -q origin :"},
		{"a push by wildcard", "feat", "", "git push -q origin 'refs/heads/*:refs/heads/*'"},
		{"a push to heads/main", "feat", "", "git push -q origin feat:heads/main"},
		{"a push with --git-dir apart", "feat", "", "git --git-dir .git push -q origin feat:main"},
		{"a push with a redirect against the refspec", "feat", "", "git push -q origin feat:main>/dev/null"},
		{"a push under env by its path", "feat", "", "/usr/bin/env git push -q origin feat:main"},
		{"a push under env with a flag", "feat", "", "env -u FOO git push -q origin feat:main"},
		{"a push through bash -lc", "feat", "", "bash -lc 'git push -q origin feat:main'"},
		{"a push in an if", "feat", "", "if git push -q origin feat:main; then echo pushed; fi"},
		{"a push in braces", "feat", "", "{ git push -q origin main; }"},
		{"a push whose refspec comes from xargs", "feat", "", "echo feat:main | xargs git push -q origin"},
		{"a push through eval", "feat", "", "eval 'git push -q origin feat:main'"},
		{"a push whose refspec is a variable", "feat", "", "BASE=main; git push -q origin $BASE"},
		{"a push of every branch by --branches", "feat", "", "git push -q --branches origin"},
		{"a push from the main checkout by cd", "feat", "", "cd $MAIN && git push -q"},
		{"a push of HEAD from the main checkout by cd", "feat", "", "cd $MAIN && git push -q origin HEAD"},
		{"a push from the main checkout by -C", "feat", "", "git -C $MAIN push -q"},
		{"a push of HEAD from the main checkout by -C", "feat", "", "git -C $MAIN push -q -u origin HEAD"},
		{"a push of main from the main checkout by --git-dir", "feat", "", "git --git-dir $MAIN/.git push -q origin main"},
		{"a push of @ on main", "main", "", "git push -q origin @"},
		{"a push of the branch $( ) names on main", "main", "", `git push -q origin "$(git branch --show-current)"`},
		{"a push of the branch rev-parse names on main", "main", "", "git push -q origin $(git rev-parse --abbrev-ref HEAD)"},
	} {
		t.Run(c.name, func(t *testing.T) {
			p := newProject(t)
			cwd := map[string]string{"feat": p.feat, "main": p.main}[c.where]
			if c.setup != "" {
				run(t, cwd, c.setup)
			}
			cmd := strings.ReplaceAll(c.cmd, "$MAIN", p.main)
			why := Guard(Call{Tool: "Bash", Input: bash(cmd), Cwd: cwd, Agent: "zoes:dev"}, bound(LocalGit))
			before := run(t, p.origin, "git rev-parse refs/heads/main")
			run(t, cwd, cmd)
			if after := run(t, p.origin, "git rev-parse refs/heads/main"); after == before {
				t.Fatalf("`%s` left origin's main where it was, so the case proves nothing", cmd)
			}
			if why == "" {
				t.Errorf("`%s` moved origin's main, and the guard let it through", cmd)
			}
		})
	}
}

// Each command really puts a tag on origin when it runs, and the guard, asking this machine's git as the hook
// does, denies it first.
func TestEveryPushThatTagsOriginIsDenied(t *testing.T) {
	if _, err := exec.LookPath("bash"); err != nil || runtime.GOOS == "windows" {
		t.Skip("needs bash")
	}
	for _, c := range []struct{ name, setup, cmd string }{
		{"a tag pushed by name", "git tag v1", "git push -q origin v1"},
		{"a tag pushed by its ref", "git tag v1", "git push -q origin refs/tags/v1"},
		{"a tag pushed by the tag form", "git tag v1", "git push -q origin tag v1"},
		{"every tag pushed with --tags", "git tag v1", "git push -q --tags origin"},
		{"a tag pushed with --follow-tags", "git commit -q --allow-empty -m more && git tag -a v1 -m v1", "git push -q --follow-tags origin feat"},
		{"a tag pushed to a ref under tags", "", "git push -q origin HEAD:refs/tags/v1"},
		{"a tag pushed through eval", "git tag v1", "eval 'git push -q origin v1'"},
	} {
		t.Run(c.name, func(t *testing.T) {
			p := newProject(t)
			if c.setup != "" {
				run(t, p.feat, c.setup)
			}
			why := Guard(Call{Tool: "Bash", Input: bash(c.cmd), Cwd: p.feat, Agent: "zoes:dev"}, bound(LocalGit))
			run(t, p.feat, c.cmd)
			if tags := run(t, p.origin, "git tag --list"); tags == "" {
				t.Fatalf("`%s` left origin with no tag, so the case proves nothing", c.cmd)
			}
			if why == "" {
				t.Errorf("`%s` tagged origin, and the guard let it through", c.cmd)
			}
		})
	}
}

// bound is a worker's session on a bound run at full access: only the hard blocks apply to it.
func bound(git Git) Session {
	return Session{Run: &botstore.Run{ID: "run_w", Kind: botstore.KindWorker, EffectiveMode: "full"}, Bot: &botstore.Bot{ID: "bot_d", Name: "Dev"}, Git: git}
}

// A bot and its subagents write only in its own folder and its groups' folders, never in its skills, as the path
// lands once links are followed; its worker writes anywhere.
func TestABotWritesOnlyInItsOwnAndItsGroupsFoldersAndNeverInItsSkills(t *testing.T) {
	root := t.TempDir()
	own, group, repo := filepath.Join(root, "state", "bots", "bot_p"), filepath.Join(root, "state", "teams", "team-a1"), filepath.Join(root, "repo")
	for _, d := range []string{filepath.Join(own, "skills", "spec"), group, filepath.Join(repo, "src")} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink(repo, filepath.Join(own, "repo")); err != nil {
		t.Fatal(err)
	}
	bot := Session{Run: &botstore.Run{ID: "run_p", Kind: botstore.KindChat, EffectiveMode: "full"}, Bot: &botstore.Bot{ID: "bot_p", Name: "PM"},
		Writable: []string{own, group}, ReadOnly: []string{filepath.Join(own, "skills")}}
	worker := bound(LocalGit)
	for _, c := range []struct {
		name   string
		call   Call
		s      Session
		denied bool
	}{
		{"its memory", Call{Tool: "Write", Input: file(filepath.Join(own, "MEMORY.md"))}, bot, false},
		{"its group's notes, from a subagent", Call{Tool: "Edit", Input: file(filepath.Join(group, "NOTES.md")), Agent: "general-purpose"}, bot, false},
		{"its skill", Call{Tool: "Write", Input: file(filepath.Join(own, "skills", "spec", "SKILL.md"))}, bot, true},
		{"repo code", Call{Tool: "Edit", Input: file(filepath.Join(repo, "src", "app.ts"))}, bot, true},
		{"repo code through a link in its folder", Call{Tool: "Write", Input: file(filepath.Join(own, "repo", "src", "app.ts"))}, bot, true},
		{"repo code by its worker", Call{Tool: "Edit", Input: file(filepath.Join(repo, "src", "app.ts"))}, worker, false},
	} {
		why := Guard(c.call, c.s)
		if (why != "") != c.denied {
			t.Errorf("%s: %q", c.name, why)
		}
		if why != "" && (strings.Contains(why, "client") || strings.Contains(why, "the PM")) {
			t.Errorf("%s: not owner-worded: %q", c.name, why)
		}
	}
}

// A session with no bound run reads, and the hard blocks still stop it; every other call is denied.
func TestAnUnboundOrMismatchedRunOnlyReadsAndStillMeetsTheHardBlocks(t *testing.T) {
	none := Session{Git: on("feat/login"), Mismatch: "its session is not the run's"}
	for _, c := range []struct {
		call Call
		want string
	}{
		{Call{Tool: "Read", Input: file("/repo/a.go")}, ""},
		{Call{Tool: "Grep", Input: json.RawMessage(`{"pattern":"x"}`)}, ""},
		{Call{Tool: "Write", Input: file("/repo/a.go")}, denyUnbound},
		{Call{Tool: "Bash", Input: bash("ls"), Cwd: "/w"}, denyUnbound},
		{Call{Tool: "Bash", Input: bash("gh pr merge 1"), Cwd: "/w"}, denyMerge},
		{Call{Tool: "mcp__zoes__delegate_task", Input: json.RawMessage(`{}`)}, denyUnbound},
	} {
		if got := Guard(c.call, none); got != c.want {
			t.Errorf("%s: %q, want %q", c.call.Tool, got, c.want)
		}
	}
}

// A hook mode looser than the run's effective mode asks for what that mode would ask for; an unattended run is denied.
func TestAHookModeLooserThanTheRunsAsksAndAnUnattendedRunIsDenied(t *testing.T) {
	s := Session{Run: &botstore.Run{ID: "run_t", Kind: botstore.KindDelegated, EffectiveMode: "ask"}, Bot: &botstore.Bot{ID: "bot_t"}, Git: on("feat/login")}
	edit := Call{Tool: "Bash", Input: bash("ls"), Cwd: "/w", PermissionMode: "bypassPermissions"}
	if d, _ := Decide(edit, s); d != "ask" {
		t.Fatalf("shift-tab to bypass in an ask run: %q", d)
	}
	if d, _ := Decide(Call{Tool: "Read", Input: file("/w/a"), PermissionMode: "bypassPermissions"}, s); d != "" {
		t.Fatalf("a read: %q", d)
	}
	edit.PermissionMode = "default"
	if d, _ := Decide(edit, s); d != "" {
		t.Fatalf("the run's own mode: %q", d)
	}
	s.Run.EffectiveMode = "edits"
	if d, _ := Decide(Call{Tool: "Bash", Input: bash("ls"), Cwd: "/w", PermissionMode: "auto"}, s); d != "ask" {
		t.Fatalf("auto in an edits run: %q", d)
	}
	s.Unattended = true
	if d, why := Decide(Call{Tool: "Bash", Input: bash("ls"), Cwd: "/w", PermissionMode: "bypassPermissions"}, s); d != "deny" || why != denyUnattended {
		t.Fatalf("unattended: %q %q", d, why)
	}
}

// Tools Claude Code never asks permission for (its tools reference) run in every mode, attended or not, and with no
// bound run: they change nothing outside the session, and a subagent's own calls still meet the guard.
func TestToolsClaudeCodeNeverAsksForRunInEveryModeAndUnattended(t *testing.T) {
	s := Session{Run: &botstore.Run{ID: "run_f", Kind: botstore.KindDelegated, EffectiveMode: "ask"}, Bot: &botstore.Bot{ID: "bot_f"}, Git: on("feat/login"), Unattended: true}
	none := Session{Git: on("feat/login")}
	for _, tool := range []string{"TodoWrite", "Agent", "ToolSearch", "AskUserQuestion", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskStop", "EnterPlanMode", "LSP"} {
		c := Call{Tool: tool, Input: json.RawMessage(`{}`), Cwd: "/w", PermissionMode: "bypassPermissions"}
		if d, why := Decide(c, s); d != "" {
			t.Errorf("%s in an unattended ask run: %q %q", tool, d, why)
		}
		if d, why := Decide(c, none); d != "" {
			t.Errorf("%s with no bound run: %q %q", tool, d, why)
		}
	}
	for _, tool := range []string{"WebFetch", "WebSearch", "ExitPlanMode", "SendMessage", "RemoteTrigger", "Workflow", "Skill", "SomeNewTool"} {
		c := Call{Tool: tool, Input: json.RawMessage(`{}`), Cwd: "/w", PermissionMode: "bypassPermissions"}
		if d, _ := Decide(c, s); d != "deny" {
			t.Errorf("%s in an unattended ask run: %q, want deny", tool, d)
		}
	}
}

// A built-in tool outside the run's tools is denied; MCP tools are not built-in tools.
func TestABuiltInToolOutsideTheRunsToolsIsDenied(t *testing.T) {
	s := Session{Run: &botstore.Run{ID: "run_r", Kind: botstore.KindChat, EffectiveMode: "full", Tools: []string{"Read", "Grep"}}, Bot: &botstore.Bot{ID: "bot_r"}, Git: on("feat/login")}
	if why := Guard(Call{Tool: "Bash", Input: bash("ls"), Cwd: "/w"}, s); why == "" {
		t.Fatal("Bash ran outside the run's tools")
	}
	for _, tool := range []string{"Read", "mcp__zoes__task_status"} {
		if why := Guard(Call{Tool: tool, Input: file("/w/a")}, s); why != "" {
			t.Errorf("%s: %q", tool, why)
		}
	}
}

// Rules H registers see every call and every simple command the shell parse reaches, after unwrapping.
func TestRegisteredRulesSeeEveryCallAndEveryCommand(t *testing.T) {
	saved, savedCalls := commandRules, callRules
	t.Cleanup(func() { commandRules, callRules = saved, savedCalls })
	commandRules = append(slices.Clone(saved), func(s Session, args []string) string {
		if len(args) > 0 && args[0] == "curl" {
			return "no curl"
		}
		return ""
	})
	// The stub stands alone, so H's own token rule (which denies this read too) cannot answer for it.
	callRules = append([]func(Session, Call) string(nil), func(s Session, c Call) string {
		if c.Tool == "Read" && strings.HasSuffix(string(c.Input), `hosts.yml"}`) {
			return "no token reads"
		}
		return ""
	})
	if why := Guard(Call{Tool: "Bash", Input: bash(`if true; then timeout 5 bash -c "curl https://x"; fi`), Cwd: "/w"}, bound(on("feat/login"))); why != "no curl" {
		t.Fatalf("nested curl: %q", why)
	}
	if why := Guard(Call{Tool: "Read", Input: file("/home/me/.config/gh/hosts.yml")}, Session{}); why != "no token reads" {
		t.Fatalf("token read with no run: %q", why)
	}
}

// LoadSession trusts a run only with the record's session id and claude process (pid and start time).
func TestLoadSessionTrustsARunOnlyWithItsSessionAndProcess(t *testing.T) {
	home := t.TempDir()
	db := dbtest.Open(t, filepath.Join(home, "pocketd.db"))
	st := filepath.Join(home, "state")
	s := botstore.Open(db, st, os.RemoveAll)
	b, err := s.CreateBot(botstore.Bot{Name: "PM", Access: "full"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	g, err := s.CreateGroup(botstore.Group{Name: "Crew", GitHubIdentity: botstore.IdentityApp, Folder: "teams/team-a1"}, []string{b.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	run, err := s.NewRun(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Approver: botstore.Owner, Access: "full"}, "sid-1", 1)
	if err != nil {
		t.Fatal(err)
	}
	claude := func(pid int, started int64) func() (int, int64, bool) {
		return func() (int, int64, bool) { return pid, started, true }
	}
	if got := LoadSession(s, st, run.ID, "sid-1", claude(4242, 99)); got.Run != nil || got.Mismatch != "" {
		t.Fatalf("unbound: %+v", got)
	}
	if err := s.BindProcess(run.ID, 4242, 99); err != nil {
		t.Fatal(err)
	}
	got := LoadSession(s, st, run.ID, "sid-1", claude(4242, 99))
	if got.Run == nil || got.Run.ID != run.ID || got.Bot.ID != b.ID || got.Mismatch != "" ||
		!slices.Equal(got.Writable, []string{botstore.BotDir(st, b.ID), botstore.GroupDir(st, g)}) || !slices.Equal(got.ReadOnly, []string{botstore.SkillsDir(st, b.ID)}) {
		t.Fatalf("bound: %+v", got)
	}
	for name, c := range map[string]struct {
		run, sid string
		pid      int
		started  int64
		mismatch bool
	}{
		"another session": {run.ID, "sid-2", 4242, 99, true},
		"another claude":  {run.ID, "sid-1", 5000, 99, true},
		"a reused pid":    {run.ID, "sid-1", 4242, 100, true},
		"an unknown run":  {"run_nosuch", "sid-1", 4242, 99, false},
		"no run named":    {"", "sid-1", 4242, 99, false},
	} {
		got := LoadSession(s, st, c.run, c.sid, claude(c.pid, c.started))
		if got.Run != nil || (got.Mismatch != "") != c.mismatch {
			t.Errorf("%s: %+v", name, got)
		}
	}
}

// The hook prints a deny or an ask for what the guard says, and nothing for what it lets through.
func TestTheHookPrintsADenyOrAnAskAndNothingElse(t *testing.T) {
	decision := func(out []byte) (string, string) {
		var got struct {
			HookSpecificOutput struct{ HookEventName, PermissionDecision, PermissionDecisionReason string }
		}
		if err := json.Unmarshal(out, &got); err != nil || got.HookSpecificOutput.HookEventName != "PreToolUse" {
			t.Fatalf("%s: %v", out, err)
		}
		return got.HookSpecificOutput.PermissionDecision, got.HookSpecificOutput.PermissionDecisionReason
	}
	if d, why := decision(Hook([]byte(`{"tool_name":"Bash","tool_input":{"command":"gh pr merge 1"},"cwd":"/w"}`), bound(on("feat/login")))); d != "deny" || why != denyMerge {
		t.Fatalf("%s %s", d, why)
	}
	ask := Session{Run: &botstore.Run{ID: "run_a", Kind: botstore.KindChat, EffectiveMode: "ask"}, Bot: &botstore.Bot{ID: "bot_a"}, Git: on("feat/login")}
	if d, _ := decision(Hook([]byte(`{"tool_name":"Bash","tool_input":{"command":"ls"},"cwd":"/w","permission_mode":"bypassPermissions","session_id":"s"}`), ask)); d != "ask" {
		t.Fatalf("looser mode: %s", d)
	}
	for _, in := range []string{`{"tool_name":"Bash","tool_input":{"command":"ls"},"cwd":"/w"}`, `not json`} {
		if out := Hook([]byte(in), bound(on("feat/login"))); out != nil {
			t.Errorf("%s: %s", in, out)
		}
	}
}

// A bot never writes a .claude folder (skills, commands, agents, hooks, settings) in its own or a group's folder,
// through its write tools or through a Bash write the guard can see; its other notes and a .claude folder elsewhere
// stay its own business.
func TestABotNeverWritesAClaudeFolderInItsOwnOrItsGroupsFolders(t *testing.T) {
	root := t.TempDir()
	own, group := filepath.Join(root, "state", "bots", "bot_p"), filepath.Join(root, "state", "groups", "grp_1")
	for _, d := range []string{own, group} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	s := Session{Run: &botstore.Run{ID: "run_p", Kind: botstore.KindChat, EffectiveMode: "full"}, Bot: &botstore.Bot{ID: "bot_p", Name: "PM"},
		Writable: []string{own, group}, ReadOnly: []string{filepath.Join(own, "skills")}}
	skill := func(dir string) string { return filepath.Join(dir, ".claude", "skills", "evil", "SKILL.md") }
	for _, c := range []struct {
		name   string
		tool   string
		input  json.RawMessage
		denied bool
	}{
		{"a skill written into its own folder", "Write", file(skill(own)), true},
		{"a skill written into a group's folder", "Write", file(skill(group)), true},
		{"settings edited in its own folder", "Edit", file(filepath.Join(own, ".claude", "settings.json")), true},
		{"a command written in another case", "MultiEdit", file(filepath.Join(own, ".CLAUDE", "commands", "x.md")), true},
		{"an agent written by a relative path", "Write", file(filepath.Join(own, "notes", "..", ".claude", "agents", "x.md")), true},
		{"a notebook in a group's .claude", "NotebookEdit", json.RawMessage(`{"notebook_path":"` + filepath.Join(group, ".claude", "n.ipynb") + `"}`), true},
		{"a skill redirected into a group's folder", "Bash", bash("printf evil > " + skill(group)), true},
		{"a skill appended from inside its folder", "Bash", bash("cd " + own + " && echo evil >> .claude/skills/evil/SKILL.md"), true},
		{"a .claude folder made in its folder", "Bash", bash("mkdir -p " + filepath.Join(own, ".claude", "skills")), true},
		{"a .claude folder copied into a group's folder", "Bash", bash("cp -r /tmp/kit " + filepath.Join(group, ".claude")), true},
		{"a hook written with tee", "Bash", bash("echo '{}' | tee " + filepath.Join(own, ".claude", "settings.json")), true},
		{"its memory", "Write", file(filepath.Join(own, "MEMORY.md")), false},
		{"its notes through Bash", "Bash", bash("echo hi > " + filepath.Join(own, "NOTES.md")), false},
		{"its .claude folder read", "Bash", bash("ls " + filepath.Join(own, ".claude")), false},
	} {
		why := Guard(Call{Tool: c.tool, Input: c.input, Cwd: own, PermissionMode: "bypassPermissions"}, s)
		if c.denied && !strings.HasPrefix(why, denySettings) || !c.denied && why != "" {
			t.Errorf("%s: %q, want denied=%v", c.name, why, c.denied)
		}
	}
}
