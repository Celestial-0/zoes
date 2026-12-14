package projectsetup

import (
	"context"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"strings"
)

// stagedDir is dir, resolved, if it is a folder strictly under this machine's Shared/handoff. Nothing else is
// ever copied from or removed.
func (m *Manager) stagedDir(dir string) (string, error) {
	if m.Shared == "" {
		return "", errors.New("This machine has no shared folder")
	}
	if !filepath.IsAbs(dir) || filepath.Clean(dir) != dir {
		return "", errors.New("The files' folder must be a clean absolute path")
	}
	root, err := filepath.EvalSymlinks(filepath.Join(m.Shared, "handoff"))
	if err != nil {
		return "", errors.New("The files' folder isn't in this machine's shared folder")
	}
	real, err := filepath.EvalSymlinks(dir)
	if err != nil {
		return "", errors.New("The files' folder isn't there")
	}
	if rel, err := filepath.Rel(root, real); err != nil || rel == "." || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
		return "", errors.New("The files' folder isn't in this machine's shared folder")
	}
	return real, nil
}

// copyStaged copies each regular file under from to the same path under to, leaving what is already there. It
// skips what could land outside to or in its git folder: a symlink, whether staged or already in to. made is the
// files it made, a failed copy's too.
func copyStaged(ctx context.Context, from, to string) (made []string, err error) {
	err = filepath.WalkDir(from, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if !d.Type().IsRegular() {
			return nil
		}
		rel, err := filepath.Rel(from, p)
		if err != nil {
			return err
		}
		parts := strings.Split(rel, string(filepath.Separator))
		if slices.Contains(parts, ".git") || !makeDirs(to, parts[:len(parts)-1]) {
			return nil
		}
		file := filepath.Join(to, rel)
		created, err := copyNew(p, file, d)
		if created {
			made = append(made, file)
		}
		return err
	})
	return made, err
}

// makeDirs makes the folders under root, false when one of them is something else, such as a symlink.
func makeDirs(root string, parts []string) bool {
	dir := root
	for _, part := range parts {
		dir = filepath.Join(dir, part)
		info, err := os.Lstat(dir)
		switch {
		case err == nil && info.IsDir():
		case errors.Is(err, fs.ErrNotExist):
			if os.Mkdir(dir, 0o755) != nil {
				return false
			}
		default:
			return false
		}
	}
	return true
}

func copyNew(from, to string, d fs.DirEntry) (created bool, err error) {
	info, err := d.Info()
	if err != nil {
		return false, err
	}
	in, err := os.Open(from)
	if err != nil {
		return false, err
	}
	defer in.Close()
	out, err := os.OpenFile(to, os.O_WRONLY|os.O_CREATE|os.O_EXCL, info.Mode().Perm())
	if errors.Is(err, fs.ErrExist) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	if _, err = io.Copy(out, in); err != nil {
		out.Close()
		return true, err
	}
	return true, out.Close()
}
