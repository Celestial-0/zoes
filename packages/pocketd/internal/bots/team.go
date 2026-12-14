package bots

import (
	"path/filepath"
	"strings"
)

// TeamsDir is the folder under pocketd's state folder that holds every Team's folder.
const TeamsDir = "teams"

// Kind is the only kind of Team Zoes makes.
const Kind = "software-house"

// ValidTeamID is "team-" and 1 to 32 of a-z, 0-9 and -: safe as a folder name and in a claude argument.
func ValidTeamID(id string) bool {
	rest, ok := strings.CutPrefix(id, "team-")
	if !ok || len(rest) < 1 || len(rest) > 32 {
		return false
	}
	return strings.IndexFunc(rest, func(r rune) bool { return !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9' || r == '-') }) < 0
}

// TeamDir is Team id's folder in teams, the folder that holds every Team's.
func TeamDir(teams, id string) string { return filepath.Join(teams, id) }

// TeamIn is the Team whose folder dir is, when it is one: a session's Team is read back from its --add-dir.
func TeamIn(dir string) (string, bool) {
	id := filepath.Base(dir)
	return id, filepath.Base(filepath.Dir(dir)) == TeamsDir && ValidTeamID(id)
}

// TeamPrompt is the line every session of Team id is told, naming its folder dir. It holds no apostrophe, which a
// resumed argv refuses.
func TeamPrompt(id, dir string) string {
	return "You work for Zoes Software house team " + id + ". The team folder is " + dir +
		": NOTES.md and requests/<slug>/ live there, and every bot of the team reads and writes it."
}
