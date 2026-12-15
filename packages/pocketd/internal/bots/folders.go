package bots

import (
	"path"
	"slices"
	"strings"
)

// Outside are files in none of folders, the globs a bot keeps to; none when it may work anywhere.
func Outside(folders, files []string) []string {
	if len(folders) == 0 {
		return nil
	}
	var out []string
	for _, f := range files {
		if !slices.ContainsFunc(folders, func(glob string) bool {
			return inFolder(strings.Split(path.Clean(glob), "/"), strings.Split(f, "/"))
		}) {
			out = append(out, f)
		}
	}
	return out
}

// inFolder says glob names file or a folder it is in; ** stands for any number of folders.
func inFolder(glob, file []string) bool {
	switch {
	case len(glob) == 0 || glob[0] == ".":
		return true
	case glob[0] == "**":
		return len(glob) == 1 || slices.ContainsFunc(tails(file), func(rest []string) bool { return inFolder(glob[1:], rest) })
	case len(file) == 0:
		return false
	}
	ok, _ := path.Match(glob[0], file[0])
	return ok && inFolder(glob[1:], file[1:])
}

func tails(parts []string) [][]string {
	var out [][]string
	for i := range parts {
		out = append(out, parts[i:])
	}
	return out
}
