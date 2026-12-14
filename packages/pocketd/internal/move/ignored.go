package move

import (
	"bytes"
	"path"
	"slices"
	"strings"

	"pocketd/internal/hostop"
	"pocketd/internal/ops"
	"pocketd/internal/proto"
)

// MaxIgnored caps the list of Ignored.
const MaxIgnored = 200

// Ignored lists the files of project a move or a setup may carry over, relative to it: the ones a move carries by
// default, then the files git ignores, skipping whole ignored folders. Only regular files that exist are listed,
// sorted by path. The default ones are kept first when there are more than MaxIgnored.
func Ignored(h *Host, project string) ([]proto.IgnoredFile, error) {
	set, err := DefaultFiles(h, project)
	if err != nil {
		return nil, err
	}
	l := &lister{h: h, project: project, seen: map[string]bool{}, dirs: map[string][]hostop.Entry{}}
	for _, rel := range set {
		l.add(rel, true)
	}
	if r, err := h.op(ops.Msg{Op: "exec", Cwd: project, Argv: []string{"git", "ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"}, TimeoutMs: 120000}); err == nil && r.Code == 0 {
		var rest []string
		for _, name := range bytes.Split(r.Stdout, []byte{0}) {
			if len(name) > 0 && name[len(name)-1] != '/' {
				rest = append(rest, string(name))
			}
		}
		slices.Sort(rest)
		for _, rel := range rest {
			l.add(rel, false)
		}
	}
	slices.SortFunc(l.files, func(a, b proto.IgnoredFile) int { return strings.Compare(a.Path, b.Path) })
	return l.files, nil
}

type lister struct {
	h       *Host
	project string
	files   []proto.IgnoredFile
	seen    map[string]bool
	dirs    map[string][]hostop.Entry
}

func (l *lister) add(rel string, def bool) {
	rel, ok := cleanRelative(rel)
	if !ok || len(l.files) >= MaxIgnored || l.seen[rel] || slices.Contains(strings.Split(rel, "/"), ".git") {
		return
	}
	l.seen[rel] = true
	dir := path.Dir(rel)
	es, ok := l.dirs[dir]
	if !ok {
		es, _ = l.h.list(l.project + "/" + dir)
		l.dirs[dir] = es
	}
	at := slices.IndexFunc(es, func(e hostop.Entry) bool { return e.Name == path.Base(rel) })
	if at < 0 || es[at].Dir || es[at].Link {
		return
	}
	l.files = append(l.files, proto.IgnoredFile{Path: rel, Size: es[at].Size, Default: def})
}
