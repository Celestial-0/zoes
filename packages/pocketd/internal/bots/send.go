package bots

import (
	"encoding/json"
	"errors"
	"path/filepath"
	"strings"

	"pocketd/internal/botstore"
)

// MaySend is the file at path as send_file may hand it to the owner. pocketd reads it, outside any hook, so the same
// rules hold here: what the run's Read may open, as the path lands once every link in it is followed, and nothing of
// pocketd's state but the folders in own.
func MaySend(run botstore.Run, state string, own []string, cwd, path string) (string, error) {
	if !filepath.IsAbs(path) {
		path = filepath.Join(cwd, path)
	}
	real, err := filepath.EvalSymlinks(path)
	if err != nil {
		return "", errors.New("There is no file at " + path)
	}
	for _, p := range []string{path, real} {
		input, _ := json.Marshal(map[string]string{"file_path": p})
		if why := Guard(Call{Tool: "Read", Input: input, Cwd: cwd}, Session{Run: &run, Git: LocalGit}); why != "" {
			return "", errors.New(why)
		}
	}
	// In any case, as macOS's disk is.
	inside := func(dir string) bool {
		d, ok := resolve(dir)
		rel, err := filepath.Rel(strings.ToLower(d), strings.ToLower(real))
		return ok && err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))
	}
	if inside(state) {
		for _, d := range own {
			if inside(d) {
				return real, nil
			}
		}
		return "", errors.New("Bots send nothing of Zoes's own state, other than files in their own and their groups' folders")
	}
	return real, nil
}
