package github

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/url"
	"path"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"pocketd/internal/proto"
)

// Proof is what an owner checks before merging tree's PR.
type Proof struct {
	PR     *proto.PR
	Behind int
	// Changed is how many files the PR changes; Files are their paths, a renamed one's under both its names.
	Changed int
	Files   []string
	// Skipped are the tests the PR skips.
	Skipped []string
	Patches []proto.ProofFile
}

// NoPR: the tree's branch has no pull request to check.
const NoPR Problem = "noPR"

// Proof reads tree's PR as GitHub has it now. With a problem, PR is what gh last said about it, if anything.
func (s *Service) Proof(ctx context.Context, tree string) (Proof, Problem) {
	pr, problem := s.Fresh(ctx, tree)
	p := Proof{PR: pr}
	if problem != "" {
		return p, problem
	}
	if pr == nil || pr.State != "OPEN" {
		return p, NoPR
	}
	out, _, err := s.gh(ctx, false, tree, behindArgv(pr.Base, pr.Head), "", actTimeout)
	if err != nil {
		return p, proofProblem(err)
	}
	if p.Behind, err = strconv.Atoi(strings.TrimSpace(out)); err != nil {
		return p, Failed
	}
	if out, _, err = s.gh(ctx, false, tree, filesArgv(pr.Number), "", actTimeout); err != nil {
		return p, proofProblem(err)
	}
	files, err := changedFiles(out)
	if err != nil || len(files) >= maxFiles {
		return p, Failed
	}
	// The files are the PR's as it is now; its checks and count are of the head and base read first.
	if out, _, err = s.gh(ctx, false, tree, endsArgv(pr.Number), "", actTimeout); err != nil {
		return p, proofProblem(err)
	}
	if strings.TrimSpace(out) != pr.Head+" "+pr.Base {
		return p, Failed
	}
	p.Changed = len(files)
	for _, f := range files {
		p.Files = append(p.Files, f.Name)
		if f.Previous != "" {
			p.Files = append(p.Files, f.Previous)
		}
	}
	p.Skipped = skippedTests(files)
	// Keep file names and counts even if GitHub returns more patch text than the chat can carry.
	remaining := 2 << 20
	for i := range files {
		if len(files[i].Patch) > remaining {
			files[i].Patch = ""
		}
		remaining -= len(files[i].Patch)
	}
	p.Patches = files
	return p, ""
}

func proofProblem(err error) Problem {
	if p := problemOf(err); p != "" {
		return p
	}
	return Failed
}

func behindArgv(base, head string) []string {
	return []string{"gh", "api", "repos/{owner}/{repo}/compare/" + url.PathEscape(base) + "..." + head, "--jq", ".behind_by"}
}

func endsArgv(number int) []string {
	return []string{"gh", "api", "repos/{owner}/{repo}/pulls/" + strconv.Itoa(number), "--jq", `.head.sha + " " + .base.ref`}
}

// maxFiles is the most files GitHub lists of a pull request, whatever it changes.
const maxFiles = 3000

func filesArgv(number int) []string {
	return []string{"gh", "api", "--paginate", "repos/{owner}/{repo}/pulls/" + strconv.Itoa(number) + "/files?per_page=100"}
}

type changedFile = proto.ProofFile

// changedFiles reads every page: gh prints one array after another.
func changedFiles(out string) ([]changedFile, error) {
	var all []changedFile
	for d := json.NewDecoder(strings.NewReader(out)); ; {
		var page []changedFile
		if err := d.Decode(&page); errors.Is(err, io.EOF) {
			return all, nil
		} else if err != nil {
			return nil, err
		}
		all = append(all, page...)
	}
}

// Ref is the repository and number of the pull request at link; zero when it isn't one's link.
func Ref(link string, number int) proto.PRRef {
	u, err := url.Parse(link)
	if err != nil {
		return proto.PRRef{}
	}
	owner, rest, _ := strings.Cut(strings.TrimPrefix(u.Path, "/"), "/")
	name, _, _ := strings.Cut(rest, "/")
	if owner == "" || name == "" {
		return proto.PRRef{}
	}
	return proto.PRRef{Repo: owner + "/" + name, Number: number}
}

// skips is how a language skips a test: call names the test itself when it has a group, else the test is the nearest
// line name matches, below it or above it.
type skips struct {
	call, name *regexp.Regexp
	above      bool
}

var (
	// .skip( only after a test function: an iterator's .skip(2) is no test.
	jsSkips = skips{call: regexp.MustCompile("(?:\\b(?:it|test|describe|context|suite)(?:\\.\\w+)*\\.skip|\\bx(?:it|describe))\\(\\s*(?:\"([^\"]+)\"|'([^']+)'|`([^`]+)`)?")}

	skipsIn = map[string]skips{
		".rs": {call: regexp.MustCompile(`#\[ignore\b`), name: regexp.MustCompile(`\bfn\s+(\w+)`)},
		".go": {call: regexp.MustCompile(`\b[tb]\.Skip\(`), name: regexp.MustCompile(`\bfunc\s+((?:Test|Benchmark|Fuzz)\w*)`), above: true},
		".py": {call: regexp.MustCompile(`@(?:pytest\.mark\.|unittest\.)?skip`), name: regexp.MustCompile(`\b(?:def|class)\s+(\w+)`)},
		".js": jsSkips, ".jsx": jsSkips, ".mjs": jsSkips, ".cjs": jsSkips, ".ts": jsSkips, ".tsx": jsSkips, ".mts": jsSkips, ".cts": jsSkips,
	}
)

// skippedTests are the tests files' added lines skip, by name, else by the line that skips them. A test whose skip only
// moved within its file isn't one.
func skippedTests(files []changedFile) []string {
	var found []string
	for _, f := range files {
		lang, ok := skipsIn[path.Ext(f.Name)]
		if !ok {
			continue
		}
		lines := strings.Split(f.Patch, "\n")
		type skip struct{ test, line string }
		removed := map[skip]int{}
		for i, l := range lines {
			for _, name := range lang.tests(lines, i, "-") {
				removed[skip{name, strings.TrimSpace(l[1:])}]++
			}
		}
		for i, l := range lines {
			for _, name := range lang.tests(lines, i, "+") {
				if same := (skip{name, strings.TrimSpace(l[1:])}); removed[same] > 0 {
					removed[same]--
				} else if !slices.Contains(found, name) {
					found = append(found, name)
				}
			}
		}
	}
	return found
}

// tests are the ones lines[i] skips, when it is one side ("+" or "-") of the change.
func (s skips) tests(lines []string, i int, side string) []string {
	text, ok := strings.CutPrefix(lines[i], side)
	if !ok {
		return nil
	}
	var names []string
	for _, m := range s.call.FindAllStringSubmatch(text, -1) {
		name := strings.Join(m[1:], "")
		if name == "" {
			name = s.nearest(lines, i, side)
		}
		names = append(names, name)
	}
	return names
}

// nearest is the test around lines[i] as side has the file, else the line itself.
func (s skips) nearest(lines []string, i int, side string) string {
	other := map[string]string{"+": "-", "-": "+"}[side]
	step := 1
	if s.above {
		step = -1
	}
	for j := i; s.name != nil && j >= 0 && j < len(lines); j += step {
		if strings.HasPrefix(lines[j], other) {
			continue
		}
		if m := s.name.FindStringSubmatch(lines[j]); m != nil {
			return m[1]
		}
		// A hunk header says the function its lines are in, and nothing past it is next to them.
		if strings.HasPrefix(lines[j], "@@") {
			break
		}
	}
	return strings.TrimSpace(lines[i][1:])
}

// MergeReviewed pins the repository and commit in the write itself. A queued merge is not a successful merge.
func (s *Service) MergeReviewed(ctx context.Context, tree string, pr proto.PRRef, commit string) error {
	out, err := s.act(ctx, tree, []string{"gh", "api", "--method", "PUT", "repos/" + pr.Repo + "/pulls/" + strconv.Itoa(pr.Number) + "/merge", "-f", "merge_method=squash", "-f", "sha=" + commit}, "")
	if err != nil {
		return err
	}
	var result struct {
		Merged bool `json:"merged"`
	}
	if json.Unmarshal([]byte(out), &result) != nil || !result.Merged {
		return errors.New("GitHub did not confirm the merge. Refresh the pull request")
	}
	s.after(tree, func(p *PR) {
		if p.Number == pr.Number {
			p.State = "MERGED"
		}
	})
	return nil
}
