package move

import (
	"errors"
	"fmt"
	"path"
	"strings"
	"sync"

	"github.com/klauspost/compress/zstd"
	"pocketd/internal/ops"
	"pocketd/internal/worktree"
)

type Placed struct {
	Path, Project, Branch string
	MadeBranch            bool
}

// placing holds one *sync.Mutex per project.
var placing sync.Map

// lockProject serializes placements into project. Git's fetch and worktree add read every worktree's
// files, and fail on one a concurrent worktree add is still writing.
func lockProject(project string) (unlock func()) {
	m, _ := placing.LoadOrStore(project, new(sync.Mutex))
	mu := m.(*sync.Mutex)
	mu.Lock()
	return mu.Unlock
}

func WriteInPieces(h *Host, file string, data []byte, piece int) error {
	if err := h.write(file, nil); err != nil {
		return err
	}
	enc, err := zstd.NewWriter(nil, zstd.WithEncoderLevel(zstd.SpeedFastest), zstd.WithWindowSize(16<<20))
	if err != nil {
		return err
	}
	defer enc.Close()
	for at := 0; at < len(data); at += piece {
		frame := enc.EncodeAll(data[at:min(at+piece, len(data))], nil)
		if _, err := h.op(ops.Msg{Op: "fs.append", Path: file, Data: frame}); err != nil {
			return err
		}
	}
	s, err := h.stat(file)
	if err != nil {
		return err
	}
	if !s.Exists || s.Size != int64(len(data)) {
		return errors.New("The file didn’t arrive whole")
	}
	return nil
}
func Send(h *Host, p Pack, id string) (string, error) {
	if !safeID(id) {
		return "", errors.New("invalid move id")
	}
	dir := h.Shared + "/move"
	if err := h.mkdir(dir); err != nil {
		return "", err
	}
	file := dir + "/" + id + ".bundle"
	return file, WriteInPieces(h, file, p.Bundle, 4<<20)
}
func Place(h *Host, project, root, name, bundle string, p Pack) (Placed, error) {
	if root == "" {
		root = h.Shared + "/worktrees/" + path.Base(project)
	}
	if _, ok := cleanRelative(name); !ok || strings.Contains(name, "/") {
		return Placed{}, errors.New("invalid worktree name")
	}
	for n := 1; n < 100; n++ {
		file := root + "/" + name
		if n > 1 {
			file = fmt.Sprintf("%s-%d", file, n)
		}
		if !exists(h, file) {
			return PlaceAt(h, project, file, bundle, p)
		}
	}
	return Placed{}, errors.New("no free worktree folder")
}
func PlaceAt(h *Host, project, file, bundle string, p Pack) (Placed, error) {
	return PlaceBranchAt(h, project, file, bundle, p, p.Branch, false)
}
func PlaceBranchAt(h *Host, project, file, bundle string, p Pack, branch string, task bool) (Placed, error) {
	defer lockProject(project)()
	placed := Placed{Project: project, Branch: branch}
	if !validBranch(branch) || !validPack(p) {
		return placed, errors.New("invalid bundle references")
	}
	for _, s := range []string{project, file} {
		if !ValidPath(s) {
			return placed, errors.New("invalid worktree path")
		}
	}
	if _, err := h.git(project, nil, "check-ref-format", "refs/heads/"+branch); err != nil {
		return placed, err
	}
	if bundle != "" {
		if !ValidPath(bundle) {
			return placed, errors.New("invalid bundle path")
		}
		if _, err := h.git(project, nil, "bundle", "verify", "-q", bundle); err != nil {
			_, _ = h.git(project, []string{"GIT_TERMINAL_PROMPT=0"}, "fetch", "-q", "origin")
			if _, err = h.git(project, nil, "bundle", "verify", "-q", bundle); err != nil {
				return placed, fmt.Errorf("The host is missing commits this code builds on: %w", err)
			}
		}
	}
	head := "refs/heads/" + branch
	_, err := h.git(project, nil, "rev-parse", "-q", "--verify", head)
	placed.MadeBranch = err != nil
	if exists(h, file) {
		dir, err := h.git(file, nil, "rev-parse", "--absolute-git-dir")
		if err != nil {
			return placed, err
		}
		mark, err := h.read(dir + "/zoes-move")
		if err != nil || string(mark) != p.Carry {
			intent, readErr := h.read(file + ".zoes-move")
			common, commonErr := h.git(file, nil, "rev-parse", "--path-format=absolute", "--git-common-dir")
			projectCommon, projectErr := h.git(project, nil, "rev-parse", "--path-format=absolute", "--git-common-dir")
			if readErr != nil || string(intent) != p.Carry || commonErr != nil || projectErr != nil || common != projectCommon {
				return placed, errors.New("worktree folder is already in use")
			}
			if err = h.write(dir+"/zoes-move", []byte(p.Carry)); err != nil {
				return placed, err
			}
		}
		if bundle != "" {
			if _, err = h.git(project, nil, "fetch", "-q", bundle, "+"+p.Carry+":"+p.Carry); err != nil {
				return placed, err
			}
		}
		placed.Path = file
	} else {
		if err = h.mkdir(path.Dir(file)); err != nil {
			return placed, err
		}
		if err = h.write(file+".zoes-move", []byte(p.Carry)); err != nil {
			return placed, err
		}
		if bundle == "" {
			_, err = h.git(project, nil, "update-ref", head, p.Tip, strings.Repeat("0", len(p.Tip)))
		} else {
			_, err = h.git(project, nil, "fetch", "-q", bundle, p.Carry+":"+head, "+"+p.Carry+":"+p.Carry)
		}
		if err != nil {
			return placed, err
		}
		if _, err = h.git(project, nil, "worktree", "add", "-q", file, branch); err != nil {
			Undo(h, placed)
			return placed, err
		}
		placed.Path = file
		dir, err := h.git(file, nil, "rev-parse", "--absolute-git-dir")
		if err != nil {
			return placed, err
		}
		if err = h.write(dir+"/zoes-move", []byte(p.Carry)); err != nil {
			return placed, err
		}
		// Before the made marker: a project scan between the two would list a task's tree.
		if task {
			if err = h.write(dir+"/"+worktree.TaskMarker, nil); err != nil {
				return placed, err
			}
		}
		if err = h.write(dir+"/anywhere", nil); err != nil {
			return placed, err
		}
	}
	tip := p.Tip
	if p.Wip != "" {
		tip = p.Wip
	}
	{
		// Retrack the previous snapshot's additions so the next reset removes deleted files.
		if previous, err := h.git(file, nil, "rev-parse", "-q", "--verify", "refs/worktree/zoes-move"); err == nil {
			if _, err = h.git(file, nil, "reset", "-q", "--hard", previous); err != nil {
				return placed, err
			}
		}
		if _, err = h.git(file, nil, "update-ref", "refs/worktree/zoes-move", tip); err != nil {
			return placed, err
		}
		if _, err = h.git(file, nil, "reset", "-q", "--hard", tip); err != nil {
			return placed, err
		}
		if _, err = h.git(file, nil, "reset", "-q", p.Tip); err != nil {
			return placed, err
		}
	}
	placed.Path, err = h.realpath(file)
	if err == nil {
		_, _ = h.git(project, nil, "update-ref", "-d", p.Carry)
		if bundle != "" {
			_ = h.remove(bundle)
		}
		_ = h.remove(file + ".zoes-move")
	}
	return placed, err
}
func validPack(p Pack) bool {
	return validBranch(p.Branch) && validOID(p.Tip) && (p.Wip == "" || validOID(p.Wip)) && strings.HasPrefix(p.Carry, "refs/anywhere/handoff/") && safeID(strings.TrimPrefix(p.Carry, "refs/anywhere/handoff/"))
}

// PlaceHere makes folder a new repository holding the pack, which must carry its whole history, on the pack's branch
// with its changes left uncommitted. A rerun finishes the folder it began; any other folder already there is refused.
func PlaceHere(h *Host, folder, bundle string, p Pack) (Placed, error) {
	placed := Placed{Project: folder, Branch: p.Branch}
	if !validPack(p) {
		return placed, errors.New("invalid bundle references")
	}
	if !ValidPath(folder) || !ValidPath(bundle) {
		return placed, errors.New("invalid folder path")
	}
	if err := h.mkdir(path.Dir(folder)); err != nil {
		return placed, err
	}
	held := ours(h, folder, p.Carry)
	if !held {
		if err := h.create(folder+".zoes-move", []byte(p.Carry)); err != nil {
			if exists(h, folder+".zoes-move") {
				return placed, errors.New("folder is already in use")
			}
			return placed, err
		}
	}
	entries, err := h.list(folder)
	if err != nil && exists(h, folder) {
		return placed, err
	}
	if b, err := h.read(folder + "/.git/zoes-move"); err != nil || string(b) != p.Carry {
		refs, err := h.git(folder, nil, "for-each-ref")
		// A crash between init and the mark leaves only an empty repository, under this move's claim.
		if !held && exists(h, folder) || len(entries) > 1 || len(entries) == 1 && (entries[0].Name != ".git" || err != nil || refs != "") {
			_ = h.remove(folder + ".zoes-move")
			return placed, errors.New("folder is already in use")
		}
	}
	mkdir := h.mkdir
	if !held {
		// Making the folder fails if anyone made it since, such as the desktop's own new Scratch folder.
		mkdir = h.mkdirNew
	}
	if err := mkdir(folder); err != nil {
		if !held {
			_ = h.remove(folder + ".zoes-move")
		}
		return placed, err
	}
	if _, err := h.git(folder, nil, "init", "-q"); err != nil {
		return placed, err
	}
	if err := h.write(folder+"/.git/zoes-move", []byte(p.Carry)); err != nil {
		return placed, err
	}
	tip := p.Tip
	if p.Wip != "" {
		tip = p.Wip
	}
	// Tracking the previous snapshot's additions again lets the checkout remove the ones deleted at the source since.
	if previous, err := h.git(folder, nil, "rev-parse", "-q", "--verify", "refs/worktree/zoes-move"); err == nil {
		if _, err = h.git(folder, nil, "reset", "-q", "--hard", previous); err != nil {
			return placed, err
		}
	}
	for _, args := range [][]string{
		{"fetch", "-q", bundle, "+" + p.Carry + ":" + p.Carry},
		{"checkout", "-q", "-f", "-B", p.Branch, p.Tip},
		{"update-ref", "refs/worktree/zoes-move", tip},
		{"reset", "-q", "--hard", tip},
		{"reset", "-q", p.Tip},
		{"update-ref", "-d", p.Carry},
	} {
		if _, err := h.git(folder, nil, args...); err != nil {
			return placed, err
		}
	}
	resolved, err := h.realpath(folder)
	if err == nil {
		placed.Path, placed.Project = resolved, resolved
		_ = h.remove(bundle)
		_ = h.remove(folder + ".zoes-move")
	}
	return placed, err
}

// ours says whether the move whose pack is carry already claimed or marked folder.
func ours(h *Host, folder, carry string) bool {
	for _, f := range []string{folder + ".zoes-move", folder + "/.git/zoes-move"} {
		if b, err := h.read(f); err == nil && string(b) == carry {
			return true
		}
	}
	return false
}
func Undo(h *Host, p Placed) {
	if p.Path != "" {
		_, _ = h.git(p.Project, nil, "worktree", "remove", "--force", p.Path)
	}
	if p.MadeBranch {
		_, _ = h.git(p.Project, nil, "branch", "-D", p.Branch)
	}
}
