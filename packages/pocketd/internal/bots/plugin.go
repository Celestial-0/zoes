package bots

import (
	"crypto/sha256"
	"embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"
)

//go:embed all:plugin
var embedded embed.FS

// hooksFile is the plugin's hooks, which Extract writes: it names the guard's command, which only the running
// pocketd knows.
const hooksFile = "hooks/hooks.json"

// guarded is every tool, so the guard's folder and token-read rules cover Read, Grep, Glob and MCP tools as well
// as commands and writes. Guard lets a tool through when none of its rules is about it.
const guarded = "*"

// HookTimeout is how long claude waits for the guard before it runs the tool anyway: long enough for a slow disk,
// with the guard's own deadline well inside it.
const HookTimeout = 30 * time.Second

// files is the plugin as Extract writes it, by its path in the plugin: what pocketd embeds, and hooks.json
// running guard before every tool.
func files(guard string) (map[string][]byte, error) {
	out := map[string][]byte{}
	err := fs.WalkDir(embedded, "plugin", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		b, err := embedded.ReadFile(path)
		out[strings.TrimPrefix(path, "plugin/")] = b
		return err
	})
	hooks := map[string]any{"hooks": map[string]any{"PreToolUse": []any{map[string]any{
		"matcher": guarded,
		"hooks":   []any{map[string]any{"type": "command", "command": guard, "timeout": int(HookTimeout / time.Second)}},
	}}}}
	out[hooksFile], _ = json.MarshalIndent(hooks, "", "  ")
	return out, err
}

// Extract writes the plugin into a folder in root named after a hash of everything in it, and returns that
// folder. guard is the shell command its PreToolUse hook runs. The same content finds its folder already
// there and writes nothing; a new pocketd with other content gets a folder of its own, so a session running
// from the old one keeps it whole.
func Extract(root, guard string) (string, error) {
	fsys, err := files(guard)
	if err != nil {
		return "", err
	}
	h := sha256.New()
	paths := slices.Sorted(maps.Keys(fsys))
	for _, p := range paths {
		h.Write([]byte(p))
		h.Write([]byte{0})
		h.Write(fsys[p])
		h.Write([]byte{0})
	}
	dir := filepath.Join(root, Plugin+"-"+hex.EncodeToString(h.Sum(nil))[:16])
	if _, err := os.Stat(dir); err == nil {
		return dir, nil
	}
	if err := os.MkdirAll(root, 0o700); err != nil {
		return "", err
	}
	tmp, err := os.MkdirTemp(root, ".extract-")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(tmp)
	for _, p := range paths {
		path := filepath.Join(tmp, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
			return "", err
		}
		if err := os.WriteFile(path, fsys[p], 0o600); err != nil {
			return "", err
		}
	}
	// Another pocketd that got there first wrote the same files.
	if err := os.Rename(tmp, dir); err != nil {
		if _, serr := os.Stat(dir); serr != nil {
			return "", errors.Join(err, serr)
		}
	}
	return dir, nil
}
