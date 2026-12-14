package move

import (
	"encoding/json"
	"errors"
	"fmt"
	"path"
	"slices"
	"strings"

	"pocketd/internal/hostop"
	"pocketd/internal/ops"
)

type Cloned struct {
	Path   string
	Pushes bool
}

func CloneProject(src *Host, from string, dst *Host, origin, into, branch, id string, send bool) (Cloned, error) {
	out := Cloned{Path: into}
	if err := validOrigin(origin); err != nil {
		return out, err
	}
	if !ValidPath(into) || !safeID(id) {
		return out, errors.New("invalid clone path")
	}
	if err := dst.mkdir(path.Dir(into)); err != nil {
		return out, err
	}
	url := httpsURL(origin)
	if url != "" && !send {
		r, err := dst.op(ops.Msg{Op: "exec", Cwd: path.Dir(into), Env: []string{"GIT_TERMINAL_PROMPT=0", "GIT_SSH_COMMAND=ssh -o BatchMode=yes"}, Argv: []string{"git", "clone", "-q", url, into}, TimeoutMs: 600000})
		if err == nil && r.Code == 0 {
			if current, _ := dst.git(into, nil, "symbolic-ref", "-q", "--short", "HEAD"); current == branch {
				_, err = dst.git(into, nil, "checkout", "-q", "--detach")
			}
			out.Pushes = true
			return out, err
		}
	}
	if exists(dst, into) {
		entries, _ := dst.list(into)
		if len(entries) > 0 {
			has, err := dst.origin(into)
			if url != "" && (err != nil || !SameOrigin(has, url)) {
				return out, fmt.Errorf("%s already holds another project", into)
			}
			if url == "" {
				if _, err := dst.git(into, nil, "rev-parse", "--git-dir"); err != nil {
					return out, err
				}
			}
		}
	}
	dir := src.Shared + "/move"
	if err := src.mkdir(dir); err != nil {
		return out, err
	}
	file := dir + "/" + id + ".history.pack"
	defer src.remove(file)
	if _, err := src.git(from, nil, "bundle", "create", "-q", file, "refs/heads/"+branch); err != nil {
		return out, err
	}
	data, err := src.read(file)
	if err != nil {
		return out, err
	}
	sent, err := Send(dst, Pack{Bundle: data}, id)
	if err != nil {
		return out, err
	}
	defer dst.remove(sent)
	if err = dst.mkdir(into); err != nil {
		return out, err
	}
	if _, err = dst.git(into, nil, "init", "-q"); err != nil {
		return out, err
	}
	if url != "" {
		set := "add"
		if _, err := dst.origin(into); err == nil {
			set = "set-url"
		}
		if _, err = dst.git(into, nil, "remote", set, "origin", url); err != nil {
			return out, err
		}
	}
	head := "refs/heads/" + branch
	if _, err = dst.git(into, nil, "fetch", "-q", sent, "+"+head+":"+head); err != nil {
		return out, err
	}
	_, err = dst.git(into, nil, "checkout", "-q", "--detach", head)
	return out, err
}

type Copied struct{ Copied, Skipped []string }

// DefaultFiles are the files of project a move carries when it isn't told which: its .env* files, then the lines of
// its .worktreeinclude, as written.
func DefaultFiles(src *Host, project string) ([]string, error) {
	es, err := src.list(project)
	if err != nil {
		return nil, err
	}
	var set []string
	for _, e := range es {
		if strings.HasPrefix(e.Name, ".env") {
			set = append(set, e.Name)
		}
	}
	slices.Sort(set)
	if data, err := src.read(project + "/.worktreeinclude"); err == nil {
		for line := range strings.Lines(string(data)) {
			line = strings.TrimSpace(line)
			if line != "" && !strings.HasPrefix(line, "#") {
				set = append(set, line)
			}
		}
	}
	return set, nil
}

func CopyFiles(src *Host, project string, dst *Host, tree string) (Copied, error) {
	set, err := DefaultFiles(src, project)
	if err != nil {
		return Copied{}, err
	}
	return CopyChosen(src, project, dst, tree, set)
}

// CopyChosen copies the files of set, relative to project, into the same places in tree.
func CopyChosen(src *Host, project string, dst *Host, tree string, set []string) (Copied, error) {
	out := Copied{}
	var err error
	seen := map[string]bool{}
	for _, rel := range set {
		normalized, ok := cleanRelative(rel)
		if ok {
			rel = normalized
			ok = !slices.Contains(strings.Split(rel, "/"), ".git")
		}
		if seen[rel] {
			continue
		}
		seen[rel] = true
		reason := ""
		if !ok {
			reason = "outside the project"
		} else {
			reason, err = copyOne(src, project, dst, tree, rel)
			if err != nil {
				return out, err
			}
		}
		if reason == "" {
			out.Copied = append(out.Copied, rel)
		} else {
			out.Skipped = append(out.Skipped, rel+": "+reason)
		}
	}
	return out, nil
}
func inside(h *Host, root, dir string) bool {
	a, ea := h.realpath(root)
	b, eb := h.realpath(dir)
	return ea == nil && eb == nil && (a == b || strings.HasPrefix(b, strings.TrimRight(a, "/")+"/"))
}
func copyOne(src *Host, project string, dst *Host, tree, rel string) (string, error) {
	srcDir, dstDir := path.Dir(project+"/"+rel), path.Dir(tree+"/"+rel)
	es, err := src.list(srcDir)
	if err != nil {
		return "missing", nil
	}
	at := slices.IndexFunc(es, func(e hostop.Entry) bool { return e.Name == path.Base(rel) })
	if at < 0 {
		return "missing", nil
	}
	e := es[at]
	if e.Dir || e.Link {
		return "not a regular file", nil
	}
	if e.Size > 1<<20 {
		return "too big", nil
	}
	if !inside(src, project, srcDir) {
		return "outside the project", nil
	}
	file := tree + "/" + rel
	if exists(dst, file) {
		return "exists", nil
	}
	parent := dstDir
	for !exists(dst, parent) && path.Dir(parent) != parent {
		parent = path.Dir(parent)
	}
	if !inside(dst, tree, parent) {
		return "outside the project", nil
	}
	data, err := src.read(project + "/" + rel)
	if err != nil {
		return "unreadable", nil
	}
	if len(data) > 1<<20 {
		return "too big", nil
	}
	if err = dst.mkdir(dstDir); err != nil {
		return "", err
	}
	return "", dst.write(file, data)
}
func setupScript(h *Host, clone string) string {
	for _, dir := range []string{clone + "/.zoes", clone + "/.anywhere"} {
		found := false
		for _, name := range []string{"config.json", "setup.sh", "teardown.sh"} {
			found = found || exists(h, dir+"/"+name)
		}
		if !found {
			continue
		}
		var cfg struct{ Setup []string }
		if data, err := h.read(dir + "/config.json"); err == nil && json.Unmarshal(data, &cfg) == nil && len(cfg.Setup) > 0 {
			return strings.Join(cfg.Setup, "\n")
		}
		if exists(h, dir+"/setup.sh") {
			return "bash '" + strings.ReplaceAll(dir+"/setup.sh", "'", `'\''`) + "'"
		}
		return ""
	}
	return ""
}
func Setup(h *Host, project, tree string) (bool, error) {
	script := setupScript(h, tree)
	if script == "" {
		script = setupScript(h, project)
	}
	if script == "" {
		return false, nil
	}
	env := []string{"ZOES_ROOT_PATH=" + project, "ANYWHERE_ROOT_PATH=" + project, "ZOES_WORKSPACE_PATH=" + tree, "ANYWHERE_WORKSPACE_PATH=" + tree, "ZOES_WORKSPACE_NAME=" + path.Base(tree), "ANYWHERE_WORKSPACE_NAME=" + path.Base(tree)}
	r, err := h.op(ops.Msg{Op: "exec", Cwd: tree, Argv: []string{"bash", "-lc", script}, Env: env, TimeoutMs: 900000})
	if err != nil {
		return false, err
	}
	if r.Code != 0 {
		lines := strings.Split(strings.TrimSpace(string(r.Stdout)+string(r.Stderr)), "\n")
		text := strings.Join(lines[max(0, len(lines)-8):], "\n")
		runes := []rune(text)
		return false, fmt.Errorf("Setup failed: %s", string(runes[max(0, len(runes)-600):]))
	}
	return true, nil
}
