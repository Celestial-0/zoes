package worktree

import (
	"context"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	"pocketd/internal/config"
	"pocketd/internal/gitcmd"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

type codedError struct{ code, message string }

func (e *codedError) Error() string { return e.message }

func coded(code, message string) error { return &codedError{code, message} }

var (
	ErrUnknownProject  = coded("unknown_project", "Unknown project")
	ErrUnknownWorktree = coded("unknown_worktree", "Not a worktree of this project")
	ErrExists          = coded("worktree_exists", "A worktree or branch with this name already exists")
	ErrInvalidName     = coded("invalid_name", "Use letters, digits, - _ or .")
	ErrReserved        = coded("worktree_exists", "That name is taken by the project's own branch")
	ErrMain            = coded(proto.CodeMainWorktree, "The main worktree can't be removed")
	ErrInUse           = coded("worktree_in_use", "Someone else works in this worktree")
)

// Code is err's wire code, or "" when it has none.
func Code(err error) string {
	var c *codedError
	if errors.As(err, &c) {
		return c.code
	}
	return ""
}

// Validate is the desktop's name rule (name_problem in pocket/src/modals/new_session.rs).
// Taken is checked first, case-insensitively as APFS is; a branch a/b owns a.
func Validate(name string, taken []string) error {
	for _, t := range taken {
		if first, _, _ := strings.Cut(t, "/"); strings.EqualFold(first, name) {
			return ErrExists
		}
	}
	safe := func(r rune) bool {
		return 'a' <= r && r <= 'z' || 'A' <= r && r <= 'Z' || '0' <= r && r <= '9' || strings.ContainsRune("-_.", r)
	}
	if name == "" || name == "HEAD" || strings.ContainsFunc(name, func(r rune) bool { return !safe(r) }) ||
		strings.HasPrefix(name, "-") || strings.HasPrefix(name, ".") || strings.HasSuffix(name, ".") ||
		strings.HasSuffix(name, ".lock") || strings.Contains(name, "..") {
		return ErrInvalidName
	}
	return nil
}

// ownBranches are the names a project's real branch usually has, besides the ones its remotes and checkout show.
var ownBranches = []string{"main", "master", "trunk", "develop", "dev"}

// Reserved is whether name is one the project's own branch has or could be taken for: the usual names, the branch
// its checkout is on, and any branch its remotes have. defaultBase and the owner's own picks resolve these, so a
// branch a phone makes under one of them would pass for the project's code. Case is ignored, as APFS does.
func Reserved(project, name string) bool {
	return OwnName(project, name) || slices.ContainsFunc(remoteBranches(project), func(b string) bool { return strings.EqualFold(b, name) })
}

// OwnName is Reserved without the remotes' branches: a usual name, or the branch the project's checkout is on.
func OwnName(project, name string) bool {
	current, _ := gitcmd.Command("-C", project, "branch", "--show-current").Output()
	own := append(slices.Clone(ownBranches), strings.TrimSpace(string(current)))
	return slices.ContainsFunc(own, func(b string) bool { return b != "" && strings.EqualFold(b, name) })
}

// Free is name, or name-2, name-3… the first that no name in taken has.
func Free(name string, taken []string) string {
	try := name
	for i := 2; errors.Is(Validate(try, taken), ErrExists) && i < 100; i++ {
		try = fmt.Sprintf("%s-%d", name, i)
	}
	return try
}

// Taken is every name a new Worktree of project can't have: its branches,
// its remotes' branches and the folders already in dir. Closing a Worktree
// deletes its folder and branch, but its pushed branch and pull request live on.
func Taken(project, dir string) ([]string, error) {
	taken, err := branches(project)
	if err != nil {
		return nil, err
	}
	taken = append(taken, remoteBranches(project)...)
	entries, _ := os.ReadDir(dir)
	for _, e := range entries {
		taken = append(taken, e.Name())
	}
	return taken, nil
}

// remoteBranches is the branches project's remotes have, without the remote's name.
func remoteBranches(project string) []string {
	out, _ := gitcmd.Command("-C", project, "for-each-ref", "--format=%(refname:lstrip=3)", "refs/remotes").Output()
	return strings.Fields(string(out))
}

// branches is project's local branches, most recently committed first.
func branches(project string) ([]string, error) {
	out, err := gitcmd.Command("-C", project, "for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", "refs/heads").Output()
	if exit, ok := errors.AsType[*exec.ExitError](err); ok {
		return nil, errors.New(strings.TrimSpace(string(exit.Stderr)))
	}
	return strings.Fields(string(out)), err
}

// Dir is the folder project's new Worktrees go in: under the root setting, else
// the shared home's worktrees.
func Dir(f registry.File, project string) string {
	if r := f.Worktree.Root; r != "" {
		return filepath.Join(r, f.Name(project))
	}
	return filepath.Join(config.SharedHome(), "worktrees", f.Name(project))
}

// Containing is the registered Project whose folder or worktrees folder holds
// dir; the deepest wins. Worktrees under ~/.worktrees, the former default, still count.
// Both sides are compared as real paths: git reports a worktree under a root
// behind a link (/tmp is /private/tmp) by its real path.
func Containing(f registry.File, dir string) (string, bool) {
	home, _ := os.UserHomeDir()
	dir = resolved(dir)
	best, depth := "", 0
	for _, p := range f.Projects {
		for _, root := range []string{p, Dir(f, p), filepath.Join(home, ".worktrees", f.Name(p))} {
			root = resolved(root)
			if (dir == root || strings.HasPrefix(dir, root+string(filepath.Separator))) && len(root) > depth {
				best, depth = p, len(root)
			}
		}
	}
	return best, depth > 0
}

// resolved is p's real path. A part that doesn't exist stays as written under its parent's real path,
// so a deleted Worktree under a root behind a link still sits under that root.
func resolved(p string) string {
	if real, err := filepath.EvalSymlinks(p); err == nil {
		return real
	}
	if parent := filepath.Dir(p); parent != p {
		return filepath.Join(resolved(parent), filepath.Base(p))
	}
	return p
}

type Created struct {
	Path, Branch, Base string
	Copied, Skipped    []string
}

// Create adds Worktree name on a new branch of the same name, then copies the
// copy set into it. Copy failures are Skipped, never fatal.
func Create(f registry.File, project, name, base string) (Created, error) {
	c, err := Add(f, project, name, base)
	if err != nil {
		return c, err
	}
	c.Copied, c.Skipped = CopyInto(project, c.Path)
	return c, nil
}

// Add is Create without the copy.
func Add(f registry.File, project, name, base string) (Created, error) {
	p, err := Prepare(f, project, name, base)
	if err != nil {
		return Created{}, err
	}
	return p.Add()
}

// Plan is a new Worktree whose name is free and valid, before git makes it.
type Plan struct {
	Project, Path, Branch, Base string
	// from is the commit the branch starts at: Base, or origin's Base once Fetch finds it newer.
	from string
}

// Prepare checks name against project's branches and folders and resolves base.
func Prepare(f registry.File, project, name, base string) (Plan, error) {
	if !slices.Contains(f.Projects, project) {
		return Plan{}, fmt.Errorf("%w: %s", ErrUnknownProject, project)
	}
	if fi, err := os.Stat(project); err != nil || !fi.IsDir() {
		return Plan{}, fmt.Errorf("%w: %s", ErrUnknownProject, project)
	}
	dir := Dir(f, project)
	taken, err := Taken(project, dir)
	if err != nil {
		return Plan{}, err
	}
	if err := Validate(name, taken); err != nil {
		return Plan{}, err
	}
	if base == "" {
		base = defaultBase(project)
	}
	return Plan{Project: project, Path: filepath.Join(dir, name), Branch: name, Base: base, from: base}, nil
}

// Fetch updates origin's Base, so the Worktree starts from whichever of it and
// the local Base holds the other. git runs in env. The note says why it starts
// from the local Base anyway, when that isn't because the local Base is newest.
func (p *Plan) Fetch(env []string) (note string) {
	all, _ := branches(p.Project)
	if !slices.Contains(all, p.Base) {
		return ""
	}
	local := "using local " + p.Base
	remote := "origin/" + p.Base
	if gitcmd.Command("-C", p.Project, "remote", "get-url", "origin").Run() != nil {
		return "No remote, " + local
	}
	if gitcmd.Command("-C", p.Project, "rev-parse", "-q", "--verify", "refs/remotes/"+remote).Run() != nil {
		return "No " + remote + ", " + local
	}
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	fetch := gitcmd.CommandContext(ctx, "-C", p.Project, "fetch", "-q", "--no-tags", "origin", "+refs/heads/"+p.Base+":refs/remotes/origin/"+p.Base)
	fetch.Env = append(slices.Clip(env), "GIT_TERMINAL_PROMPT=0")
	if fetch.Run() != nil {
		return "Couldn't fetch, " + local
	}
	switch {
	case ancestor(p.Project, remote, p.Base):
		return ""
	case ancestor(p.Project, p.Base, remote):
		p.from = remote
		return ""
	}
	return p.Base + " has diverged from origin, " + local
}

func ancestor(project, a, b string) bool {
	return gitcmd.Command("-C", project, "merge-base", "--is-ancestor", a, b).Run() == nil
}

// Add makes the Worktree on its new branch. The branch tracks nothing, even
// when it starts from origin. Its Path is the real one, as List reports it.
func (p Plan) Add() (Created, error) {
	if out, err := gitcmd.Command("-C", p.Project, "worktree", "add", "-q", "--no-track", "-b", p.Branch, "--", p.Path, p.from).CombinedOutput(); err != nil {
		return Created{}, errors.New(strings.TrimSpace(string(out)))
	}
	mark(p.Path)
	path := p.Path
	if real, err := filepath.EvalSymlinks(path); err == nil {
		path = real
	}
	return Created{Path: path, Branch: p.Branch, Base: p.Base}, nil
}

// defaultBase is main, master, the current branch, else HEAD. Unlike the desktop's
// default_base (pocket/src/modals/form.rs) it never falls back to the newest branch,
// which a branch a phone made could win.
func defaultBase(project string) string {
	all, _ := branches(project)
	current, _ := gitcmd.Command("-C", project, "branch", "--show-current").Output()
	for _, b := range []string{"main", "master", strings.TrimSpace(string(current))} {
		if b != "" && slices.Contains(all, b) {
			return b
		}
	}
	return "HEAD"
}

// LostCommits is how many commits deleting branches together would lose:
// those no other branch, remote or tag holds (lost_branch_commits in
// crates/git/src/git.rs).
func LostCommits(project string, branches ...string) int {
	// A branch already gone loses nothing, and would fail the count for the rest.
	branches = slices.DeleteFunc(slices.Clone(branches), func(b string) bool {
		return gitcmd.Command("-C", project, "show-ref", "--verify", "--quiet", "refs/heads/"+b).Run() != nil
	})
	if len(branches) == 0 {
		return 0
	}
	args := []string{"-C", project, "rev-list", "--count"}
	for _, b := range branches {
		args = append(args, "refs/heads/"+b)
	}
	args = append(args, "--not")
	// --exclude matches the names --branches lists, which lack refs/heads/.
	for _, b := range branches {
		args = append(args, "--exclude="+b)
	}
	out, err := gitcmd.Command(append(args, "--branches", "--remotes", "--tags")...).Output()
	if err != nil {
		return 0
	}
	n, _ := strconv.Atoi(strings.TrimSpace(string(out)))
	return n
}

// DetachedCommits is how many commits deleting the detached Worktree at tree
// would lose: those on its HEAD no branch, remote or tag holds.
func DetachedCommits(tree string) int {
	out, err := gitcmd.Command("-C", tree, "rev-list", "--count", "HEAD", "--not", "--branches", "--remotes", "--tags").Output()
	if err != nil {
		return 0
	}
	n, _ := strconv.Atoi(strings.TrimSpace(string(out)))
	return n
}

// DirtyFiles is how many files in the Worktree at tree have uncommitted changes, untracked ones included.
func DirtyFiles(tree string) (int, error) {
	out, err := gitcmd.Command("-C", tree, "status", "--porcelain", "--untracked-files=all").Output()
	if err != nil {
		return 0, err
	}
	return len(strings.FieldsFunc(string(out), func(r rune) bool { return r == '\n' })), nil
}

// ErrFolderStays is a Worktree git removed whose folder couldn't be deleted.
var ErrFolderStays = errors.New("The worktree is removed, but its folder couldn't be deleted")

// folderWait bounds how long Remove tries to delete a folder something still writes in.
const folderWait = 2 * time.Second

// Remove deletes a linked Worktree's folder, uncommitted changes included, as
// the desktop does; its branch stays.
func Remove(f registry.File, project, path string) error {
	if !slices.Contains(f.Projects, project) {
		return fmt.Errorf("%w: %s", ErrUnknownProject, project)
	}
	ws, err := List(project)
	if err != nil {
		return fmt.Errorf("%w: %s", ErrUnknownProject, project)
	}
	abs, _ := filepath.Abs(path)
	if real, err := filepath.EvalSymlinks(abs); err == nil {
		abs = real
	}
	is := func(w Worktree) bool { return w.Path == abs }
	i := slices.IndexFunc(ws, is)
	switch {
	case i < 0:
		return fmt.Errorf("%w: %s", ErrUnknownWorktree, path)
	case ws[i].Main:
		return ErrMain
	}
	folder, _ := os.Lstat(abs)
	out, err := gitcmd.Command("-C", project, "worktree", "remove", "--force", abs).CombinedOutput()
	if err == nil {
		return nil
	}
	// A file written while git deletes the folder fails it, and git forgets the worktree all the same.
	list, listErr := gitcmd.Command("-C", project, "worktree", "list", "--porcelain").Output()
	if listErr != nil || slices.ContainsFunc(parse(string(list)), is) {
		return errors.New(strings.TrimSpace(string(out)))
	}
	return removeFolder(abs, folder)
}

// removeFolder deletes the folder at path while it's still the one was describes.
func removeFolder(path string, was fs.FileInfo) error {
	// Held open, so what a process puts at path, or links to from it, meanwhile stays out of reach.
	root, err := os.OpenRoot(path)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return fmt.Errorf("%w: %w", ErrFolderStays, err)
	}
	defer root.Close()
	if is, err := root.Stat("."); err != nil || !os.SameFile(is, was) {
		return fmt.Errorf("%w: something else is at %s now", ErrFolderStays, path)
	}
	for deadline := time.Now().Add(folderWait); ; time.Sleep(100 * time.Millisecond) {
		err := empty(root)
		if err == nil {
			err = gone(os.Remove(path))
		}
		if err == nil {
			return nil
		}
		if time.Now().After(deadline) {
			return fmt.Errorf("%w: %s: %w", ErrFolderStays, path, err)
		}
	}
}

// empty deletes what one walk of root finds. os.RemoveAll reads a folder again until it's empty, so it may never
// return while something writes there.
func empty(root *os.Root) error {
	var dirs []string
	err := fs.WalkDir(root.FS(), ".", func(p string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return gone(err)
		case p == ".":
			return nil
		case d.IsDir():
			dirs = append(dirs, p)
			return nil
		}
		return gone(root.Remove(p))
	})
	if err != nil {
		return err
	}
	for _, dir := range slices.Backward(dirs) {
		if err := gone(root.Remove(dir)); err != nil {
			return err
		}
	}
	return nil
}

// gone is err, or nil when it says the file is already gone.
func gone(err error) error {
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	return err
}
