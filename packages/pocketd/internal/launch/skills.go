package launch

import (
	"encoding/json"
	"os"
	"path/filepath"

	"pocketd/internal/botstore"
)

// skillsPlugin rebuilds run's own plugin folder, state/bot-runs/<run>/plugin, holding a copy of each of bot's
// skills whose SKILL.md still hashes to what the owner approved, and returns it. It returns "" when no skill
// qualifies, and the folder is then gone. Built afresh at each launch and resume, so an approval, a reject or a
// file changed on disk counts from the run's next start.
func skillsPlugin(st string, store *botstore.Store, run, bot string) (string, error) {
	skills, err := store.ApprovedSkills(bot)
	if err != nil {
		return "", err
	}
	runDir := filepath.Join(st, "bot-runs", run)
	dir := filepath.Join(runDir, "plugin")
	if err := os.RemoveAll(dir); err != nil {
		return "", err
	}
	if len(skills) == 0 {
		return "", nil
	}
	if err := os.MkdirAll(runDir, 0o700); err != nil {
		return "", err
	}
	tmp, err := os.MkdirTemp(runDir, ".plugin-*")
	if err != nil {
		return "", err
	}
	if err := fillSkillsPlugin(tmp, skills); err != nil {
		os.RemoveAll(tmp)
		return "", err
	}
	if err := os.Rename(tmp, dir); err != nil {
		os.RemoveAll(tmp)
		return "", err
	}
	return dir, nil
}

// fillSkillsPlugin writes a plugin named bot-skills into dir, with skills (name -> SKILL.md) under skills/.
func fillSkillsPlugin(dir string, skills map[string][]byte) error {
	manifest, err := json.Marshal(map[string]string{"name": "bot-skills", "description": "This bot's own skills, as its owner approved them."})
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Join(dir, ".claude-plugin"), 0o700); err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(dir, ".claude-plugin", "plugin.json"), manifest, 0o600); err != nil {
		return err
	}
	for name, body := range skills {
		skill := filepath.Join(dir, "skills", name)
		if err := os.MkdirAll(skill, 0o700); err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(skill, "SKILL.md"), body, 0o600); err != nil {
			return err
		}
	}
	return nil
}
