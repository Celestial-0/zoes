// Package checkpoint keeps what a folder held at a moment as a commit under a hidden ref, and puts files back
// from one. A chat's turns are checkpointed when they start and end, so the app can show what one turn changed
// and take it back.
//
// Nothing here touches the user's HEAD, index, stash or branch: a capture stages into a scratch index of its
// own, and a restore writes only the work tree, only at the paths it is given.
package checkpoint

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"

	"pocketd/internal/hostop"
)

// Prefix holds every checkpoint ref. refs/anywhere is Zoes's own namespace, which it leaves out wherever it
// counts the user's commits; it is never pushed.
const Prefix = "refs/anywhere/checkpoints/"

// MaxFile is the largest untracked file a capture takes: a build output nobody ignored would grow the repo by
// its size at every turn.
const MaxFile = 20 << 20

// Ref is the ref a session's turn is kept under, at its start or its end.
func Ref(session string, turn int64, end bool) string {
	at := "start"
	if end {
		at = "end"
	}
	return Prefix + refPart(session) + "/" + strconv.FormatInt(turn, 10) + "/" + at
}

// SessionPrefix holds every ref of a session's turns.
func SessionPrefix(session string) string { return Prefix + refPart(session) + "/" }

// refPart is s as one ref component: git refuses some characters and sequences in a ref name.
func refPart(s string) string {
	var b strings.Builder
	for _, r := range s {
		switch {
		case r >= 'a' && r <= 'z', r >= 'A' && r <= 'Z', r >= '0' && r <= '9', r == '-', r == '_':
			b.WriteRune(r)
		default:
			b.WriteByte('_')
		}
	}
	if b.Len() == 0 {
		return "_"
	}
	return b.String()
}

// Git runs git; tests and the daemon pass the environment git should see.
type Git struct {
	// Env is the environment for git; nil is this process's.
	Env func() []string
}

// Snapshot is one capture.
type Snapshot struct {
	Commit string
	// Head is the commit HEAD was on; "" on an unborn branch.
	Head string
	// Branch is the branch checked out; "" when HEAD is detached.
	Branch string
	// Skipped are untracked files left out for their size, relative to the top of the work tree.
	Skipped []string
}

// Change is one path a range changed, relative to the top of the work tree. Added and Removed are lines; a
// binary file has neither.
type Change struct {
	Path    string
	Added   int
	Removed int
	Binary  bool
}

// Failed is git refusing, with what it said.
type Failed struct {
	Code   int
	Stderr string
}

func (f *Failed) Error() string {
	if f.Code == -1 {
		return "git took too long"
	}
	return fmt.Sprintf("git exited %d: %s", f.Code, strings.TrimSpace(f.Stderr))
}

var locks sync.Map // git common dir → chan struct{}, holding one token while locked

// lock serializes captures and restores per repository, worktrees of one repo included: they share objects and
// refs.
func (g Git) lock(ctx context.Context, top string) (func(), error) {
	common, err := g.run(ctx, top, nil, nil, "rev-parse", "--path-format=absolute", "--git-common-dir")
	if err != nil {
		return nil, err
	}
	m, _ := locks.LoadOrStore(strings.TrimSpace(string(common)), make(chan struct{}, 1))
	held := m.(chan struct{})
	select {
	case held <- struct{}{}:
		return func() { <-held }, nil
	case <-ctx.Done():
		return nil, ctx.Err()
	}
}

func (g Git) env(extra ...string) []string {
	env := os.Environ()
	if g.Env != nil {
		env = g.Env()
	}
	return append(slices.Clip(env), append([]string{"GIT_TERMINAL_PROMPT=0", "GIT_OPTIONAL_LOCKS=0"}, extra...)...)
}

func (g Git) run(ctx context.Context, dir string, extra []string, stdin []byte, args ...string) ([]byte, error) {
	argv := append([]string{"git", "-c", "core.quotepath=off", "-C", dir}, args...)
	code, out, errOut, err := hostop.Run(ctx, g.env(extra...), "", argv, stdin, 0)
	if err != nil {
		return nil, err
	}
	if ctx.Err() != nil {
		return nil, &Failed{Code: -1}
	}
	if code != 0 {
		return out, &Failed{Code: code, Stderr: string(errOut)}
	}
	return out, nil
}

// Top is the top of the work tree holding dir.
func (g Git) Top(ctx context.Context, dir string) (string, error) {
	out, err := g.run(ctx, dir, nil, nil, "rev-parse", "--show-toplevel")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(out)), nil
}

// Capture keeps what dir's work tree holds now, tracked and untracked files but not ignored ones, as a commit
// under ref. The commit's parent is HEAD, so the branch's history explains it in git log --all.
func (g Git) Capture(ctx context.Context, dir, ref, message string) (Snapshot, error) {
	top, err := g.Top(ctx, dir)
	if err != nil {
		return Snapshot{}, err
	}
	unlock, err := g.lock(ctx, top)
	if err != nil {
		return Snapshot{}, err
	}
	defer unlock()
	var snap Snapshot
	if out, err := g.run(ctx, top, nil, nil, "rev-parse", "--verify", "-q", "HEAD^{commit}"); err == nil {
		snap.Head = strings.TrimSpace(string(out))
	}
	if out, err := g.run(ctx, top, nil, nil, "symbolic-ref", "-q", "--short", "HEAD"); err == nil {
		snap.Branch = strings.TrimSpace(string(out))
	}
	gitDir, err := g.run(ctx, top, nil, nil, "rev-parse", "--path-format=absolute", "--git-dir")
	if err != nil {
		return Snapshot{}, err
	}
	index := filepath.Join(strings.TrimSpace(string(gitDir)), fmt.Sprintf("zoes-checkpoint-index-%d", time.Now().UnixNano()))
	defer os.Remove(index)
	defer os.Remove(index + ".lock")
	scratch := []string{"GIT_INDEX_FILE=" + index}
	// A copy of the real index keeps the stat data that lets `add` skip unchanged files; one read from HEAD hashes
	// every file in the tree.
	if !g.copyIndex(ctx, top, index) {
		tree := []string{"read-tree", "--empty"}
		if snap.Head != "" {
			tree = []string{"read-tree", snap.Head}
		}
		if _, err := g.run(ctx, top, scratch, nil, tree...); err != nil {
			return Snapshot{}, err
		}
	}
	if snap.Skipped, err = g.large(ctx, top); err != nil {
		return Snapshot{}, err
	}
	// Every change in the tree, but the large untracked files; paths come on stdin so there is no limit on them.
	spec := []byte(":/\x00")
	for _, p := range snap.Skipped {
		spec = append(spec, ":(top,exclude,literal)"+p+"\x00"...)
	}
	if _, err := g.run(ctx, top, scratch, spec, "add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"); err != nil {
		return Snapshot{}, err
	}
	tree, err := g.run(ctx, top, scratch, nil, "write-tree")
	if err != nil {
		return Snapshot{}, err
	}
	args := []string{"commit-tree", strings.TrimSpace(string(tree)), "-m", message}
	if snap.Head != "" {
		args = append(args, "-p", snap.Head)
	}
	commit, err := g.run(ctx, top, identity, nil, args...)
	if err != nil {
		return Snapshot{}, err
	}
	snap.Commit = strings.TrimSpace(string(commit))
	if _, err := g.run(ctx, top, nil, nil, "update-ref", "-m", "checkpoint", ref, snap.Commit); err != nil {
		return Snapshot{}, err
	}
	return snap, nil
}

// identity names the checkpoint commits, so a capture works when the user's git has no name or email set.
var identity = []string{"GIT_AUTHOR_NAME=Zoes", "GIT_AUTHOR_EMAIL=checkpoint@zoes.invalid",
	"GIT_COMMITTER_NAME=Zoes", "GIT_COMMITTER_EMAIL=checkpoint@zoes.invalid"}

// large are the untracked, unignored files over MaxFile, relative to top.
// copyIndex puts a copy of the work tree's own index at to; false when it has none.
func (g Git) copyIndex(ctx context.Context, top, to string) bool {
	own, err := g.run(ctx, top, nil, nil, "rev-parse", "--path-format=absolute", "--git-path", "index")
	if err != nil {
		return false
	}
	b, err := os.ReadFile(strings.TrimSpace(string(own)))
	return err == nil && os.WriteFile(to, b, 0o600) == nil
}

func (g Git) large(ctx context.Context, top string) ([]string, error) {
	out, err := g.run(ctx, top, nil, nil, "ls-files", "-z", "--others", "--exclude-standard")
	if err != nil {
		return nil, err
	}
	var big []string
	for p := range strings.SplitSeq(string(out), "\x00") {
		if p == "" {
			continue
		}
		if info, err := os.Lstat(filepath.Join(top, p)); err == nil && info.Mode().IsRegular() && info.Size() > MaxFile {
			big = append(big, p)
		}
	}
	return big, nil
}

// Changes are the paths that differ between two commits, with their line counts. A rename is a deletion and an
// addition, so each side can be put back on its own.
func (g Git) Changes(ctx context.Context, dir, from, to string) ([]Change, error) {
	out, err := g.run(ctx, dir, nil, nil, "diff", "--numstat", "-z", "--no-renames", from, to, "--")
	if err != nil {
		return nil, err
	}
	var changes []Change
	for rec := range strings.SplitSeq(string(out), "\x00") {
		if rec == "" {
			continue
		}
		added, rest, _ := strings.Cut(rec, "\t")
		removed, path, ok := strings.Cut(rest, "\t")
		if !ok {
			continue
		}
		c := Change{Path: path}
		if added == "-" {
			c.Binary = true
		} else {
			c.Added, _ = strconv.Atoi(added)
			c.Removed, _ = strconv.Atoi(removed)
		}
		changes = append(changes, c)
	}
	return changes, nil
}

// Resolve is the commit ref names; "" when there is none.
func (g Git) Resolve(ctx context.Context, dir, ref string) string {
	out, err := g.run(ctx, dir, nil, nil, "rev-parse", "--verify", "-q", ref+"^{commit}")
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

// Blobs are the object ids paths have in commit; a path commit lacks is not in the map, and a submodule maps to
// "" because its files are not the checkpoint's to put back.
func (g Git) Blobs(ctx context.Context, dir, commit string, paths []string) (map[string]string, error) {
	var in bytes.Buffer
	for _, p := range paths {
		in.WriteString(commit + ":" + p + "\n")
	}
	out, err := g.run(ctx, dir, nil, in.Bytes(), "cat-file", "--batch-check=%(objectname) %(objecttype)")
	if err != nil {
		return nil, err
	}
	blobs := map[string]string{}
	lines := strings.Split(strings.TrimRight(string(out), "\n"), "\n")
	for i, p := range paths {
		if i >= len(lines) {
			break
		}
		switch id, kind, _ := strings.Cut(lines[i], " "); kind {
		case "blob":
			blobs[p] = id
		case "commit":
			blobs[p] = ""
		}
	}
	return blobs, nil
}

// Same reports which of paths hold, in the work tree now, what they hold in commit: a path absent from both is
// the same.
func (g Git) Same(ctx context.Context, dir, commit string, paths []string) (map[string]bool, error) {
	top, err := g.Top(ctx, dir)
	if err != nil {
		return nil, err
	}
	blobs, err := g.Blobs(ctx, top, commit, paths)
	if err != nil {
		return nil, err
	}
	same := map[string]bool{}
	var files []string
	var in bytes.Buffer
	for _, p := range paths {
		info, statErr := os.Lstat(filepath.Join(top, p))
		want, has := blobs[p]
		switch {
		case statErr != nil || !has:
			same[p] = statErr != nil && !has
		case want == "":
			same[p] = true // a submodule: its files are its own repo's
		case info.Mode()&os.ModeSymlink != 0:
			target, err := os.Readlink(filepath.Join(top, p))
			same[p] = err == nil && g.hash(ctx, top, []byte(target)) == want
		case info.Mode().IsRegular():
			files = append(files, p)
			in.WriteString(p + "\n")
		}
	}
	if len(files) > 0 {
		// The id the file would get if added, through the same clean filters a capture used.
		out, err := g.run(ctx, top, nil, in.Bytes(), "hash-object", "--stdin-paths")
		if err != nil {
			return nil, err
		}
		ids := strings.Split(strings.TrimSpace(string(out)), "\n")
		for i, p := range files {
			same[p] = i < len(ids) && ids[i] == blobs[p]
		}
	}
	return same, nil
}

func (g Git) hash(ctx context.Context, dir string, content []byte) string {
	out, err := g.run(ctx, dir, nil, content, "hash-object", "--stdin")
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

// Restored is what a restore did.
type Restored struct {
	// Written were put back with their content at the checkpoint, Removed didn't exist there and are gone.
	Written []string
	Removed []string
}

// Restore puts paths, relative to the top of dir's work tree, back to what commit holds: a path commit has is
// written with its content and mode, one it lacks is deleted. Nothing else in the tree, the index or HEAD
// changes. When a write fails, every path goes back to what before holds, and the error says what failed.
func (g Git) Restore(ctx context.Context, dir, commit string, paths []string, before string) (Restored, error) {
	top, err := g.Top(ctx, dir)
	if err != nil {
		return Restored{}, err
	}
	unlock, err := g.lock(ctx, top)
	if err != nil {
		return Restored{}, err
	}
	defer unlock()
	done, err := g.put(ctx, top, commit, paths)
	if err == nil {
		return done, nil
	}
	if before != "" {
		if _, undo := g.put(context.WithoutCancel(ctx), top, before, paths); undo != nil {
			return Restored{}, fmt.Errorf("%w; putting the files back failed too: %v", err, undo)
		}
	}
	return Restored{}, err
}

func (g Git) put(ctx context.Context, top, commit string, paths []string) (Restored, error) {
	blobs, err := g.Blobs(ctx, top, commit, paths)
	if err != nil {
		return Restored{}, err
	}
	var r Restored
	var spec []byte
	for _, p := range paths {
		if id, ok := blobs[p]; ok && id != "" {
			r.Written = append(r.Written, p)
			spec = append(spec, p+"\x00"...)
		}
	}
	for _, p := range r.Written {
		// restore would take the folder, and whatever the user keeps in it, to put the file back.
		if info, err := os.Lstat(filepath.Join(top, p)); err == nil && info.IsDir() {
			return Restored{}, fmt.Errorf("%s is a folder now", p)
		}
	}
	if len(r.Written) > 0 {
		// restore runs the repo's smudge filters (it is the user's own action in gitcmd), so LFS and git-crypt
		// files come back as they were checked out, not as their blobs.
		if _, err := g.run(ctx, top, []string{"GIT_LITERAL_PATHSPECS=1"}, spec,
			"restore", "--source="+commit, "--worktree", "--pathspec-from-file=-", "--pathspec-file-nul"); err != nil {
			return Restored{}, err
		}
	}
	for _, p := range paths {
		if _, ok := blobs[p]; ok {
			continue
		}
		full := filepath.Join(top, p)
		if linked(top, filepath.Dir(full)) {
			return r, fmt.Errorf("%s is behind a symlink now", p)
		}
		if err := os.Remove(full); err != nil && !errors.Is(err, os.ErrNotExist) {
			return r, err
		}
		r.Removed = append(r.Removed, p)
		removeEmptyParents(top, filepath.Dir(full))
	}
	return r, nil
}

// linked is whether dir, or a folder between top and it, is a symlink, which could lead out of the work tree.
func linked(top, dir string) bool {
	for dir != top && strings.HasPrefix(dir, top+string(filepath.Separator)) {
		if info, err := os.Lstat(dir); err == nil && info.Mode()&os.ModeSymlink != 0 {
			return true
		}
		dir = filepath.Dir(dir)
	}
	return false
}

// removeEmptyParents removes dir and its parents up to top while they are empty, as git does for a deleted file.
func removeEmptyParents(top, dir string) {
	for dir != top && strings.HasPrefix(dir, top+string(filepath.Separator)) {
		if os.Remove(dir) != nil {
			return
		}
		dir = filepath.Dir(dir)
	}
}

// Delete removes every ref under prefix; their commits go at the repo's next gc.
func (g Git) Delete(ctx context.Context, dir, prefix string) error {
	out, err := g.run(ctx, dir, nil, nil, "for-each-ref", "--format=%(refname)", prefix)
	if err != nil {
		return err
	}
	var in bytes.Buffer
	for ref := range strings.SplitSeq(strings.TrimSpace(string(out)), "\n") {
		if ref != "" {
			in.WriteString("delete " + ref + "\n")
		}
	}
	if in.Len() == 0 {
		return nil
	}
	_, err = g.run(ctx, dir, nil, in.Bytes(), "update-ref", "--stdin")
	return err
}

// SetRef points ref at commit.
func (g Git) SetRef(ctx context.Context, dir, ref, commit string) error {
	_, err := g.run(ctx, dir, nil, nil, "update-ref", ref, commit)
	return err
}

// Branch is the branch dir has checked out; "" when HEAD is detached.
func (g Git) Branch(ctx context.Context, dir string) string {
	out, err := g.run(ctx, dir, nil, nil, "symbolic-ref", "-q", "--short", "HEAD")
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

// CommitsSince is how many commits HEAD reaches that from doesn't; 0 when either is missing.
func (g Git) CommitsSince(ctx context.Context, dir, from string) int {
	if from == "" {
		return 0
	}
	out, err := g.run(ctx, dir, nil, nil, "rev-list", "--count", from+"..HEAD")
	if err != nil {
		return 0
	}
	n, _ := strconv.Atoi(strings.TrimSpace(string(out)))
	return n
}

// GitDir is the git directory dir's refs and objects live in, shared by every worktree of the repo.
func (g Git) GitDir(ctx context.Context, dir string) (string, error) {
	out, err := g.run(ctx, dir, nil, nil, "rev-parse", "--path-format=absolute", "--git-common-dir")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(out)), nil
}
