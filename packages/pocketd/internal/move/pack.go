package move

import (
	"errors"
	"fmt"
	"strings"
	"time"
)

type Pack struct {
	Branch, Tip, Wip, Carry string
	Bundle                  []byte
	Commits, Files          int
}

func PackTree(h *Host, cwd, id string) (Pack, error) {
	return packTree(h, cwd, id, nil)
}

func packTree(h *Host, cwd, id string, have []string) (Pack, error) {
	var p Pack
	if !safeID(id) {
		return p, errors.New("invalid move id")
	}
	dir := h.Shared + "/move"
	if err := h.mkdir(dir); err != nil {
		return p, err
	}
	index, file := dir+"/"+id+".index", dir+"/"+id+".pack"
	defer h.remove(index)
	defer h.remove(file)
	if entries, err := h.list(dir); err == nil {
		for _, e := range entries {
			if (strings.HasSuffix(e.Name, ".index") || strings.HasSuffix(e.Name, ".pack")) && e.Mtime < time.Now().Add(-time.Hour).UnixMilli() {
				_ = h.remove(dir + "/" + e.Name)
			}
		}
	}
	branch, err := h.git(cwd, nil, "symbolic-ref", "-q", "--short", "HEAD")
	if err != nil {
		return p, errors.New("This worktree isn’t on a branch")
	}
	if !validBranch(branch) {
		return p, errors.New("invalid source branch")
	}
	p.Branch = branch
	if p.Tip, err = h.git(cwd, nil, "rev-parse", "HEAD"); err != nil {
		return p, err
	}
	if !validOID(p.Tip) {
		return p, errors.New("invalid source commit")
	}
	env := []string{"GIT_INDEX_FILE=" + index}
	if _, err = h.git(cwd, env, "read-tree", "HEAD"); err != nil {
		return p, err
	}
	if _, err = h.git(cwd, env, "add", "-A"); err != nil {
		return p, err
	}
	tree, err := h.git(cwd, env, "write-tree")
	if err != nil {
		return p, err
	}
	base, err := h.git(cwd, nil, "rev-parse", "HEAD^{tree}")
	if err != nil {
		return p, err
	}
	if !validOID(tree) || !validOID(base) {
		return p, errors.New("invalid source tree")
	}
	if tree != base {
		p.Wip, err = h.git(cwd, nil, "commit-tree", tree, "-p", p.Tip, "-m", "Zoes move: uncommitted changes")
		if err != nil {
			return p, err
		}
	}
	if p.Wip != "" && !validOID(p.Wip) {
		return p, errors.New("invalid snapshot commit")
	}
	p.Carry = "refs/anywhere/handoff/" + id
	tip := p.Tip
	if p.Wip != "" {
		tip = p.Wip
	}
	if _, err = h.git(cwd, nil, "update-ref", p.Carry, tip); err != nil {
		return p, err
	}
	defer h.git(cwd, nil, "update-ref", "-d", p.Carry)
	args := []string{"bundle", "create", "-q", file, "refs/heads/" + branch, p.Carry, "--not"}
	if have == nil {
		leave := "--remotes=origin"
		if n, _ := h.git(cwd, nil, "rev-list", "--count", p.Tip, "--not", "--remotes=origin"); n == "0" {
			leave = p.Tip + "^@"
		}
		args = append(args, leave)
	} else {
		args = append(args, have...)
	}
	missing, err := h.git(cwd, nil, append([]string{"rev-list", tip, "--not"}, args[7:]...)...)
	if err != nil {
		return p, err
	}
	if missing != "" {
		if _, err = h.git(cwd, nil, args...); err != nil {
			return p, err
		}
		if p.Bundle, err = h.read(file); err != nil {
			return p, err
		}
	}
	n, _ := h.git(cwd, nil, "rev-list", "--count", "HEAD", "--not", "--remotes")
	_, _ = fmt.Sscan(n, &p.Commits)
	changes, _ := h.git(cwd, nil, "status", "--porcelain")
	if changes != "" {
		p.Files = len(strings.Split(changes, "\n"))
	}
	return p, nil
}
func Holds(h *Host, cwd, oid string) bool {
	_, err := h.git(cwd, nil, "merge-base", "--is-ancestor", oid, "HEAD")
	return err == nil
}
