package move

import (
	"errors"
	"fmt"
	"path"
	"strings"

	"github.com/klauspost/compress/zstd"
	"pocketd/internal/ops"
)

type Placed struct {
	Path, Project, Branch string
	MadeBranch            bool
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
	return PlaceBranchAt(h, project, file, bundle, p, p.Branch)
}
func PlaceBranchAt(h *Host, project, file, bundle string, p Pack, branch string) (Placed, error) {
	placed := Placed{Project: project, Branch: branch}
	if !validBranch(branch) || !validBranch(p.Branch) || !validOID(p.Tip) || p.Wip != "" && !validOID(p.Wip) || !strings.HasPrefix(p.Carry, "refs/anywhere/handoff/") || !safeID(strings.TrimPrefix(p.Carry, "refs/anywhere/handoff/")) {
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
func Undo(h *Host, p Placed) {
	if p.Path != "" {
		_, _ = h.git(p.Project, nil, "worktree", "remove", "--force", p.Path)
	}
	if p.MadeBranch {
		_, _ = h.git(p.Project, nil, "branch", "-D", p.Branch)
	}
}
