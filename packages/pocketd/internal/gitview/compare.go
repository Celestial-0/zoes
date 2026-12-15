package gitview

import (
	"errors"
	"slices"
	"strings"
	"time"

	"pocketd/internal/proto"
)

// ErrUnknownRef: a compare's ref names no commit.
var ErrUnknownRef = errors.New("No branch or commit by that name")

type comparison struct {
	at      time.Time
	compare proto.GitCompare
}

// Compare is one page of what HEAD committed since it left against
// (`against...HEAD`, crates/git/src/compare.rs read), files sorted by path.
// An against of `from..to`, as a chat turn's checkpoints, is what to changed
// from from.
// A page past the first comes from the read that served the first, while it
// is fresh, so pages agree.
func (s *Service) Compare(tree, against string, cursor, limit int) (proto.GitCompare, error) {
	if limit <= 0 {
		limit = DefaultStatusPage
	}
	key := tree + "\x00" + against
	s.mu.Lock()
	c, ok := s.compared[key]
	s.mu.Unlock()
	if cursor == 0 || !ok || time.Since(c.at) > pageFor {
		full, err := s.readCompare(tree, against)
		if err != nil {
			return proto.GitCompare{}, err
		}
		c = comparison{time.Now(), full}
		s.mu.Lock()
		if s.compared == nil {
			s.compared = map[string]comparison{}
		}
		s.compared[key] = c
		s.mu.Unlock()
	}
	page := c.compare
	files := page.Files
	lo, hi := min(cursor, len(files)), min(cursor+limit, len(files))
	page.Files = files[lo:hi]
	if hi < len(files) {
		page.NextCursor = &hi
	}
	return proto.NewGitCompare(page), nil
}

func (s *Service) readCompare(tree, against string) (proto.GitCompare, error) {
	from, to := against, "HEAD"
	revs := []string{against}
	if a, b, ok := Range(against); ok {
		from, to, revs = a, b, []string{a, b}
	}
	for _, rev := range revs {
		if err := s.isCommit(tree, rev); err != nil {
			return proto.GitCompare{}, err
		}
	}
	if to == "HEAD" {
		// Where HEAD left against, so a compare shows what a PR would; against itself when they share no history.
		if fork, err := s.text(tree, "merge-base", against, "HEAD"); err == nil {
			from = fork
		}
	}
	files, err := s.changedFiles(tree, from, to)
	if err != nil {
		return proto.GitCompare{}, err
	}
	slices.SortFunc(files, func(a, b proto.CommitFile) int { return strings.Compare(a.Path, b.Path) })
	c := proto.GitCompare{Tree: tree, Against: against, Files: files}
	c.Totals.Files = len(files)
	for _, f := range files {
		if f.Added != nil {
			c.Totals.Added += *f.Added
			c.Totals.Removed += *f.Removed
		}
	}
	return c, nil
}

// isCommit is nil when rev names a commit, ErrUnknownRef when it names none.
func (s *Service) isCommit(tree, rev string) error {
	if strings.HasPrefix(rev, "-") {
		return ErrUnknownRef
	}
	if _, err := s.git(tree, nil, readTimeout, []string{"rev-parse", "--verify", "--quiet", rev + "^{commit}"}); err != nil {
		if _, ok := errors.AsType[*Failed](err); ok {
			return ErrUnknownRef
		}
		return err
	}
	return nil
}

// Range is the two commits a ref of `from..to` names, as crates/git/src/compare.rs
// range reads it; a branch name can't hold "..".
func Range(ref string) (from, to string, ok bool) {
	from, to, ok = strings.Cut(ref, "..")
	if !ok || from == "" || to == "" || strings.HasPrefix(to, ".") {
		return "", "", false
	}
	return from, to, true
}

// WorkDiff is how much tree's branch changed since it left its base, with what isn't committed yet. Zero on a branch
// with no base. Files git doesn't track aren't in it.
func (s *Service) WorkDiff(tree string) (proto.WorkDiff, error) {
	branch, _ := s.text(tree, "symbolic-ref", "-q", "--short", "HEAD")
	upstream, _ := s.text(tree, "rev-parse", "--abbrev-ref", "@{u}")
	base := s.baseFor(tree, branch, upstream)
	if base == "" {
		return proto.WorkDiff{}, nil
	}
	fork, err := s.text(tree, "merge-base", base, "HEAD")
	if err != nil {
		return proto.WorkDiff{}, err
	}
	out, err := s.git(tree, nil, readTimeout, []string{"diff", "--numstat", "-z", "-M", fork})
	if err != nil {
		return proto.WorkDiff{}, err
	}
	var d proto.WorkDiff
	for _, n := range parseNumstat(out) {
		d.Files++
		d.Additions += n.added
		d.Deletions += n.removed
	}
	return d, nil
}
