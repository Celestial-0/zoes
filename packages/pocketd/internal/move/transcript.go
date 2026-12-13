package move

import (
	"bytes"
	"encoding/json"
	"errors"
	"path"
	"strings"
	"unicode"
	"unicode/utf8"

	"pocketd/internal/ops"
)

type Transcript struct{ Provider, ID, File, Rel string }

func codexHome(h *Host) string {
	if p := h.getenv("CODEX_HOME"); p != "" && ValidPath(p) {
		return p
	}
	return h.Home + "/.codex"
}
func claudeProjects(h *Host) string {
	if p := h.getenv("CLAUDE_CONFIG_DIR"); p != "" && ValidPath(p) {
		return p + "/projects"
	}
	return h.Home + "/.claude/projects"
}
func FindTranscript(h *Host, provider, id string) (Transcript, error) {
	t := Transcript{Provider: provider, ID: id}
	if !safeID(id) || (provider != "claude" && provider != "codex") {
		return t, errors.New("invalid conversation")
	}
	own, sub, name := codexHome(h)+"/sessions", "sessions", "rollout-*-"+id+".jsonl"
	if provider == "claude" {
		own, sub, name = claudeProjects(h), "projects", id+".jsonl"
	}
	roots := []string{own}
	for _, accounts := range []string{h.Home + "/.anywhere/accounts/" + provider, h.Shared + "/accounts/" + provider} {
		es, _ := h.list(accounts)
		for _, e := range es {
			if e.Dir && safeID(e.Name) {
				roots = append(roots, accounts+"/"+e.Name+"/"+sub)
			}
		}
	}
	r, err := h.op(ops.Msg{Op: "fs.find", Roots: roots, Name: name})
	if err != nil {
		return t, err
	}
	if !ValidPath(r.Path) {
		return t, errors.New("The source has no copy of the conversation")
	}
	for _, root := range roots {
		if rel, ok := strings.CutPrefix(r.Path, root+"/"); ok {
			if _, ok = cleanRelative(rel); ok {
				t.File, t.Rel = r.Path, rel
				return t, nil
			}
		}
	}
	return t, errors.New("conversation is outside its root")
}
func LatestTranscript(h *Host, provider, cwd string) (Transcript, error) {
	if provider != "claude" {
		return Transcript{}, errors.New("no conversation")
	}
	es, err := h.list(claudeProjects(h) + "/" + ClaudeSlug(cwd))
	if err != nil {
		return Transcript{}, err
	}
	newest := ""
	var at int64
	for _, e := range es {
		if !e.Dir && strings.HasSuffix(e.Name, ".jsonl") && e.Mtime >= at {
			newest, at = e.Name, e.Mtime
		}
	}
	return FindTranscript(h, provider, strings.TrimSuffix(newest, ".jsonl"))
}
func Native(p string) string {
	if len(p) > 2 && p[1] == ':' && (p[2] == '/' || p[2] == '\\') {
		return strings.ReplaceAll(p, "/", `\`)
	}
	return p
}
func ClaudeSlug(p string) string {
	return strings.Map(func(r rune) rune {
		if r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' {
			return r
		}
		return '-'
	}, p)
}
func Paths(h *Host, cwd string) []string {
	list := []string{cwd}
	if p, err := h.realpath(cwd); err == nil && p != cwd {
		list = append(list, p)
	}
	for _, p := range append([]string{}, list...) {
		if native := Native(p); native != p {
			list = append(list, native)
		}
	}
	return list
}
func jsonText(s string) string {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	_ = enc.Encode(s)
	text := strings.TrimSuffix(b.String(), "\n")
	return text[1 : len(text)-1]
}

func Moved(text, from, to string) string {
	was, now := "/", "/"
	if strings.Contains(from, `\`) {
		was = `\\`
	}
	if strings.Contains(to, `\`) {
		now = `\\`
	}
	from, to = jsonText(from), jsonText(to)
	if from == "" {
		return text
	}
	var out strings.Builder
	for {
		at := strings.Index(text, from)
		if at < 0 {
			out.WriteString(text)
			return out.String()
		}
		out.WriteString(text[:at])
		text = text[at+len(from):]
		r, _ := utf8.DecodeRuneInString(text)
		whole := !(unicode.IsLetter(r) || unicode.IsNumber(r) || strings.ContainsRune("-_.", r))
		if whole {
			out.WriteString(to)
		} else {
			out.WriteString(from)
		}
		if whole && was != now {
			end := pathEnd(text)
			out.WriteString(strings.ReplaceAll(text[:end], was, now))
			text = text[end:]
		}
	}
}
func pathEnd(s string) int {
	for i := 0; i < len(s); {
		if s[i] == '\\' && i+1 < len(s) && s[i+1] == '\\' {
			i += 2
			continue
		}
		if strings.ContainsRune("\\\"'`,;()[]{}<>| \t\r\n", rune(s[i])) {
			return i
		}
		i++
	}
	return len(s)
}
func Carry(src, dst *Host, t Transcript, from []string, to string) (string, error) {
	if !safeID(t.ID) || !ValidPath(t.File) || !ValidPath(to) {
		return "", errors.New("invalid transcript path")
	}
	data, err := src.read(t.File)
	if err != nil {
		return "", err
	}
	if !utf8.Valid(data) {
		return "", errors.New("conversation is not UTF-8")
	}
	text := string(data)
	for _, p := range from {
		text = Moved(text, p, Native(to))
	}
	var file string
	if t.Provider == "claude" {
		projects := claudeProjects(dst)
		raw, _ := dst.run("", nil, "claude", "auth", "status")
		var status struct{ ProjectsDirectory string }
		_ = json.Unmarshal([]byte(raw), &status)
		if status.ProjectsDirectory != "" {
			if !ValidPath(status.ProjectsDirectory) {
				return "", errors.New("invalid projects directory")
			}
			projects = status.ProjectsDirectory
		}
		file = projects + "/" + ClaudeSlug(to) + "/" + t.ID + ".jsonl"
	} else if t.Provider == "codex" {
		rel, ok := cleanRelative(t.Rel)
		if !ok {
			return "", errors.New("invalid transcript relative path")
		}
		file = codexHome(dst) + "/sessions/" + rel
	} else {
		return "", errors.New("unsupported conversation")
	}
	if err = dst.mkdir(path.Dir(file)); err != nil {
		return "", err
	}
	return file, WriteInPieces(dst, file, []byte(text), 16<<20)
}

func textThere(text string, from []string, to string) string {
	raw, _ := json.Marshal(text)
	moved := string(raw)
	for _, path := range from {
		moved = Moved(moved, path, Native(to))
	}
	var out string
	_ = json.Unmarshal([]byte(moved), &out)
	return out
}
