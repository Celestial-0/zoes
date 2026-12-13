package registry

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// originCache holds each folder's git origin until the config that names it changes.
type originCache struct {
	mu sync.Mutex
	by map[string]origin
}

type origin struct {
	config  string
	modTime time.Time
	size    int64
	url     string
}

// of is the `origin` URL of the repo at path, "" when it has none or path isn't a repo. git runs only when the
// repo's config file differs from the one the answer came from.
func (c *originCache) of(path string) string {
	config := gitConfig(path)
	var mod time.Time
	var size int64
	if fi, err := os.Stat(config); config != "" && err == nil {
		mod, size = fi.ModTime(), fi.Size()
	} else {
		config = ""
	}
	c.mu.Lock()
	have, ok := c.by[path]
	c.mu.Unlock()
	if ok && have.config == config && have.modTime.Equal(mod) && have.size == size {
		return have.url
	}
	url := ""
	if config != "" {
		url = gitOrigin(path)
	}
	c.mu.Lock()
	if c.by == nil {
		c.by = map[string]origin{}
	}
	c.by[path] = origin{config, mod, size, url}
	c.mu.Unlock()
	return url
}

// gitConfig is the file holding the remotes of the repo at path: its own, or the main repo's when path is a worktree.
// "" when path isn't a repo.
func gitConfig(path string) string {
	dot := filepath.Join(path, ".git")
	fi, err := os.Stat(dot)
	if err != nil {
		return ""
	}
	if fi.IsDir() {
		return filepath.Join(dot, "config")
	}
	raw, err := os.ReadFile(dot)
	if err != nil {
		return ""
	}
	dir, ok := strings.CutPrefix(strings.TrimSpace(string(raw)), "gitdir:")
	if !ok {
		return ""
	}
	dir = strings.TrimSpace(dir)
	if !filepath.IsAbs(dir) {
		dir = filepath.Join(path, dir)
	}
	if raw, err := os.ReadFile(filepath.Join(dir, "commondir")); err == nil {
		common := strings.TrimSpace(string(raw))
		if !filepath.IsAbs(common) {
			common = filepath.Join(dir, common)
		}
		dir = common
	}
	return filepath.Join(dir, "config")
}

func gitOrigin(path string) string {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "git", "-C", path, "remote", "get-url", "origin")
	cmd.Env = append(os.Environ(), "GIT_TERMINAL_PROMPT=0")
	out, err := cmd.Output()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}
