package move

import (
	"errors"
	"fmt"
	"net/url"
	"path"
	"strings"
	"unicode"
)

type Wanted struct{ Origin, Repo, Branch, Agent string }
type Problem struct{ Kind, Provider, Branch, Repo, Origin, Into string }
type Probe struct {
	Project  string
	Problems []Problem
}

func (p Probe) Ready() bool { return p.Project != "" && len(p.Problems) == 0 }
func (p Probe) ReadyFor(boat bool) bool {
	if !boat {
		return p.Ready()
	}
	for _, p := range p.Problems {
		if p.Kind != "project" && p.Kind != "signin" {
			return false
		}
	}
	return true
}
func httpsURL(s string) string {
	s = strings.TrimSpace(s)
	for _, prefix := range []string{"git@github.com:", "ssh://git@github.com/"} {
		if p, ok := strings.CutPrefix(s, prefix); ok {
			return "https://github.com/" + strings.TrimSuffix(strings.TrimRight(p, "/"), ".git") + ".git"
		}
	}
	return s
}

// SameOrigin says whether a and b name one repository, a GitHub SSH address and its HTTPS one included.
func SameOrigin(a, b string) bool {
	norm := func(s string) string {
		return strings.ToLower(strings.TrimSuffix(strings.TrimRight(httpsURL(s), "/"), ".git"))
	}
	return norm(a) == norm(b)
}
func SignedIn(h *Host, provider string, login bool) bool {
	var args []string
	switch provider {
	case "claude":
		args = []string{"claude", "auth", "status"}
	case "codex":
		args = []string{"codex", "login", "status"}
	default:
		return true
	}
	if login {
		args = []string{"bash", "-lc", strings.Join(args, " ")}
	}
	_, err := h.run("", nil, args...)
	return err == nil
}
func Check(h *Host, projects []string, w Wanted, holds func(string) bool) Probe {
	p := Probe{}
	cloned := h.Home + "/code/" + w.Repo
	if exists(h, cloned) {
		projects = append(append([]string{}, projects...), cloned)
	}
	for _, project := range projects {
		if !ValidPath(project) {
			continue
		}
		origin, err := h.origin(project)
		if w.Origin != "" && err == nil && SameOrigin(origin, w.Origin) || w.Origin == "" && path.Base(project) == w.Repo {
			p.Project = project
			break
		}
	}
	if p.Project == "" {
		p.Problems = append(p.Problems, Problem{Kind: "project", Repo: w.Repo, Origin: w.Origin, Into: cloned})
	} else {
		oid, err := h.git(p.Project, nil, "rev-parse", "-q", "--verify", "refs/heads/"+w.Branch)
		if err == nil {
			list, _ := h.git(p.Project, nil, "worktree", "list", "--porcelain")
			if strings.Contains("\n"+list+"\n", "\nbranch refs/heads/"+w.Branch+"\n") || !holds(oid) {
				p.Problems = append(p.Problems, Problem{Kind: "branch", Branch: w.Branch})
			}
		}
	}
	if w.Agent != "" && !SignedIn(h, w.Agent, false) {
		p.Problems = append(p.Problems, Problem{Kind: "signin", Provider: w.Agent})
	}
	return p
}
func (p Problem) Error() string {
	switch p.Kind {
	case "project":
		return p.Repo + " isn’t on this machine"
	case "signin":
		return p.Provider + " isn’t signed in on this machine"
	case "branch":
		return p.Branch + " is already on this machine"
	}
	return fmt.Sprint(p.Kind)
}

func validOrigin(origin string) error {
	if origin == "" {
		return nil
	}
	if strings.HasPrefix(origin, "-") || strings.ContainsFunc(origin, func(r rune) bool { return unicode.IsControl(r) || unicode.IsSpace(r) }) {
		return errors.New("invalid git address")
	}
	if ValidPath(origin) {
		return nil
	}
	if !strings.Contains(origin, "://") {
		host, p, ok := strings.Cut(origin, ":")
		if ok && host != "" && p != "" && !strings.ContainsAny(host, "/\\") && !strings.HasPrefix(p, ":") {
			return nil
		}
		return errors.New("invalid git address")
	}
	u, err := url.Parse(origin)
	if err != nil || u.Hostname() == "" || u.Path == "" || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("invalid git address")
	}
	if u.User != nil {
		if _, password := u.User.Password(); password || u.Scheme != "ssh" {
			return errors.New("git addresses cannot contain credentials")
		}
	}
	switch u.Scheme {
	case "http", "https", "ssh", "git":
		return nil
	}
	return errors.New("unsupported git transport")
}
