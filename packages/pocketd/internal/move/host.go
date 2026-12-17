package move

import (
	"context"
	"errors"
	"fmt"
	"path"
	"slices"
	"strings"
	"time"

	"pocketd/internal/hostop"
	"pocketd/internal/ops"
)

type Host struct {
	Home, Shared string
	Call         func(ops.Msg) (ops.Msg, error)
}

func ValidPath(p string) bool {
	p = strings.ReplaceAll(p, `\`, "/")
	if strings.ContainsRune(p, 0) || !(strings.HasPrefix(p, "/") || len(p) > 2 && (p[0] >= 'a' && p[0] <= 'z' || p[0] >= 'A' && p[0] <= 'Z') && p[1] == ':' && p[2] == '/') {
		return false
	}
	for _, part := range strings.Split(p, "/") {
		if part == ".." {
			return false
		}
	}
	return true
}
func Local(home, shared string, env func() []string) *Host {
	h := &Host{Home: home, Shared: shared}
	h.Call = func(m ops.Msg) (ops.Msg, error) {
		var r ops.Msg
		var err error
		switch m.Op {
		case "exec":
			r.Code, r.Stdout, r.Stderr, err = hostop.Run(context.Background(), slices.Concat(env(), m.Env), m.Cwd, m.Argv, nil, time.Duration(m.TimeoutMs)*time.Millisecond)
		case "fs.read":
			r.Data, r.Size, r.Truncated, err = hostop.Read(m.Path, m.Offset, m.Max)
		case "fs.write":
			err = hostop.Write(m.Path, m.Data, m.Create)
		case "fs.append":
			err = hostop.Append(m.Path, m.Data)
		case "fs.mkdir":
			err = hostop.Mkdir(m.Path, m.Parents)
		case "fs.remove":
			err = hostop.Remove(m.Path, false)
		case "fs.stat":
			var s hostop.Info
			s, err = hostop.Stat(m.Path)
			r.Exists, r.Size = s.Exists, s.Size
		case "fs.list":
			r.Entries, err = hostop.List(context.Background(), env(), m.Path)
		case "git.origin":
			r.Text, err = hostop.Origin(context.Background(), env(), m.Path)
		case "fs.fingerprint":
			r.Text, err = hostop.Fingerprint(m.Path)
		case "fs.realpath":
			r.Path, err = hostop.Realpath(m.Path)
		case "fs.find":
			r.Path, err = hostop.Find(m.Roots, m.Name, 0)
		case "env.get":
			r.Values = hostop.Getenv(env(), m.Names)
		default:
			err = fmt.Errorf("unknown move operation %s", m.Op)
		}
		return r, err
	}
	return h
}
func (h *Host) op(m ops.Msg) (ops.Msg, error) {
	for _, p := range []string{m.Path, m.Cwd} {
		if p != "" && !ValidPath(p) {
			return ops.Msg{}, errors.New("paths must be absolute without traversal")
		}
	}
	for _, p := range m.Roots {
		if !ValidPath(p) {
			return ops.Msg{}, errors.New("invalid search root")
		}
	}
	return h.Call(m)
}
func (h *Host) run(cwd string, env []string, args ...string) (string, error) {
	if cwd == "" {
		cwd = h.Home
	}
	r, err := h.op(ops.Msg{Op: "exec", Cwd: cwd, Env: env, Argv: args, TimeoutMs: 120000})
	if err != nil {
		return "", err
	}
	if r.Code != 0 {
		return "", fmt.Errorf("%s", strings.TrimSpace(string(r.Stderr))+" ("+args[0]+" failed)")
	}
	return strings.TrimSpace(string(r.Stdout)), nil
}
func (h *Host) git(cwd string, env []string, args ...string) (string, error) {
	return h.run(cwd, env, append([]string{"git", "-c", "user.name=Zoes", "-c", "user.email=move@zoes.local"}, args...)...)
}
func (h *Host) read(p string) ([]byte, error) {
	var data []byte
	for {
		r, err := h.op(ops.Msg{Op: "fs.read", Path: p, Offset: int64(len(data)), Max: 4 << 20})
		if err != nil {
			return nil, err
		}
		data = append(data, r.Data...)
		if int64(len(data)) >= r.Size {
			return data, nil
		}
		if len(r.Data) == 0 {
			return nil, errors.New("file shrank while reading")
		}
	}
}
func (h *Host) write(p string, data []byte) error {
	_, err := h.op(ops.Msg{Op: "fs.write", Path: p, Data: data})
	return err
}
func (h *Host) create(p string, data []byte) error {
	_, err := h.op(ops.Msg{Op: "fs.write", Path: p, Data: data, Create: true})
	return err
}
func (h *Host) mkdirNew(p string) error {
	_, err := h.op(ops.Msg{Op: "fs.mkdir", Path: p})
	return err
}
func (h *Host) mkdir(p string) error {
	_, err := h.op(ops.Msg{Op: "fs.mkdir", Path: p, Parents: true})
	return err
}
func (h *Host) remove(p string) error          { _, err := h.op(ops.Msg{Op: "fs.remove", Path: p}); return err }
func (h *Host) stat(p string) (ops.Msg, error) { return h.op(ops.Msg{Op: "fs.stat", Path: p}) }
func (h *Host) list(p string) ([]hostop.Entry, error) {
	r, e := h.op(ops.Msg{Op: "fs.list", Path: p})
	return r.Entries, e
}
func (h *Host) realpath(p string) (string, error) {
	r, e := h.op(ops.Msg{Op: "fs.realpath", Path: p})
	return r.Path, e
}
func (h *Host) getenv(name string) string {
	r, _ := h.op(ops.Msg{Op: "env.get", Names: []string{name}})
	return r.Values[name]
}
func cleanRelative(p string) (string, bool) {
	if p == "" || strings.ContainsAny(p, "\\:\x00") || strings.HasPrefix(p, "/") {
		return "", false
	}
	p = path.Clean(p)
	return p, p != "." && p != ".." && !strings.HasPrefix(p, "../")
}
func safeID(id string) bool {
	if id == "" || len(id) > 128 {
		return false
	}
	for _, c := range id {
		if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-' || c == '_') {
			return false
		}
	}
	return true
}
func exists(h *Host, p string) bool { r, err := h.stat(p); return err == nil && r.Exists }

func (h *Host) origin(cwd string) (string, error) {
	r, err := h.op(ops.Msg{Op: "git.origin", Path: cwd})
	return r.Text, err
}
