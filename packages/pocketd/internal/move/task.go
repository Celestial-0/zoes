package move

import (
	"cmp"
	"errors"
	"fmt"
	"pocketd/internal/gitcmd"
	"pocketd/internal/worktree"
	"strings"
)

const LargeTaskBundle = 50 * 1024 * 1024

func validBranch(branch string) bool {
	return !strings.HasPrefix(branch, "-") && gitcmd.Command("check-ref-format", "refs/heads/"+branch).Run() == nil
}

func validOID(s string) bool {
	if len(s) != 40 && len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}

func PackFor(src *Host, cwd string, dst *Host, project, id string) (Pack, error) {
	refs, err := dst.git(project, nil, "for-each-ref", "--format=%(objectname)")
	if err != nil {
		return Pack{}, fmt.Errorf("Read destination commits: %w", err)
	}
	have := []string{}
	for _, oid := range strings.Fields(refs) {
		if !validOID(oid) {
			return Pack{}, errors.New("invalid destination commit")
		}
		if _, err = src.git(cwd, nil, "cat-file", "-e", oid+"^{commit}"); err == nil {
			have = append(have, oid)
		}
	}
	return packTree(src, cwd, id, have)
}

func TaskHeads(h *Host, project string) ([]string, error) {
	refs, err := h.git(project, nil, "for-each-ref", "--format=%(objectname)")
	if err != nil {
		return nil, err
	}
	return strings.Fields(refs), nil
}

func PackTask(h *Host, cwd, id string, heads []string) (Pack, error) {
	have := []string{}
	for _, oid := range heads {
		if !validOID(oid) {
			return Pack{}, errors.New("invalid task commit")
		}
		if _, err := h.git(cwd, nil, "cat-file", "-e", oid+"^{commit}"); err == nil {
			have = append(have, oid)
		}
	}
	return packTree(h, cwd, id, have)
}

func TaskResult(h *Host, placed Placed, initial Pack, heads []string, id string) (Pack, bool, error) {
	result, err := PackTask(h, placed.Path, id+"-result", heads)
	if err != nil {
		return result, false, err
	}
	before, err := h.git(placed.Path, nil, "rev-parse", cmp.Or(initial.Wip, initial.Tip)+"^{tree}")
	if err != nil {
		return result, false, err
	}
	after, err := h.git(placed.Path, nil, "rev-parse", cmp.Or(result.Wip, result.Tip)+"^{tree}")
	return result, before != after, err
}

func FetchTask(h *Host, cwd string, result Pack, name, id string) (string, error) {
	branch, err := TaskBranch(name)
	if err != nil {
		return "", err
	}
	if !validOID(result.Tip) || result.Wip != "" && !validOID(result.Wip) || !strings.HasPrefix(result.Carry, "refs/anywhere/handoff/") || !safeID(strings.TrimPrefix(result.Carry, "refs/anywhere/handoff/")) {
		return "", errors.New("invalid task result")
	}
	if _, err := h.git(cwd, nil, "show-ref", "--verify", "--quiet", "refs/heads/"+branch); err == nil {
		branch += "-" + id
	}
	if !validBranch(branch) {
		return "", errors.New("invalid result branch")
	}
	if len(result.Bundle) == 0 {
		_, err = h.git(cwd, nil, "update-ref", "refs/heads/"+branch, cmp.Or(result.Wip, result.Tip), strings.Repeat("0", len(result.Tip)))
	} else {
		file, sendErr := Send(h, result, id+"-result")
		if sendErr != nil {
			return "", sendErr
		}
		defer h.remove(file)
		_, err = h.git(cwd, nil, "fetch", "-q", file, result.Carry+":refs/heads/"+branch)
	}
	return branch, err
}

func TaskBranch(name string) (string, error) {
	if !safeID(name) || strings.HasPrefix(name, "-") || strings.HasSuffix(name, ".lock") {
		return "", errors.New("invalid task name")
	}
	return "zoes/task-" + name, nil
}

func PlaceTask(dst *Host, project, id string, p Pack) (Placed, error) {
	branch, err := TaskBranch(id)
	if err != nil {
		return Placed{}, err
	}
	file := ""
	if len(p.Bundle) > 0 {
		if file, err = Send(dst, p, id); err != nil {
			return Placed{}, fmt.Errorf("Send caller's code: %w", err)
		}
	}
	p.Bundle = nil
	return PlaceBranchAt(dst, project, dst.Shared+"/worktrees/tasks/"+id, file, p, branch, true)
}

func ReturnTask(src *Host, cwd string, dst *Host, placed Placed, initial Pack, name, id string) (string, error) {
	branch, err := TaskBranch(name)
	if err != nil {
		return "", err
	}
	result, err := PackFor(dst, placed.Path, src, cwd, id+"-result")
	if err != nil {
		return "", err
	}
	initialTree, err := dst.git(placed.Path, nil, "rev-parse", cmp.Or(initial.Wip, initial.Tip)+"^{tree}")
	if err != nil {
		return "", err
	}
	finalTree, err := dst.git(placed.Path, nil, "rev-parse", cmp.Or(result.Wip, result.Tip)+"^{tree}")
	if err != nil {
		return "", err
	}
	if finalTree == initialTree {
		Undo(dst, placed)
		return "", nil
	}
	if _, err = src.git(cwd, nil, "show-ref", "--verify", "--quiet", "refs/heads/"+branch); err == nil {
		branch += "-" + id
	}
	if _, err = TaskBranch(strings.TrimPrefix(branch, "zoes/task-")); err != nil {
		return "", err
	}
	if len(result.Bundle) == 0 {
		_, err = src.git(cwd, nil, "update-ref", "refs/heads/"+branch, cmp.Or(result.Wip, result.Tip), strings.Repeat("0", len(result.Tip)))
	} else {
		file, sendErr := Send(src, result, id+"-result")
		if sendErr != nil {
			return "", sendErr
		}
		defer src.remove(file)
		_, err = src.git(cwd, nil, "fetch", "-q", file, result.Carry+":refs/heads/"+branch)
	}
	if err != nil {
		// The kept tree holds the task's work: list it again, as the sidebar shows an agent's tree it couldn't reap.
		if dir, dirErr := dst.git(placed.Path, nil, "rev-parse", "--absolute-git-dir"); dirErr == nil {
			_ = dst.remove(dir + "/" + worktree.TaskMarker)
		}
		return "", fmt.Errorf("Fetch result (remote worktree kept): %w", err)
	}
	Undo(dst, placed)
	return branch, nil
}
