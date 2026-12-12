package botstore

import (
	"crypto/rand"
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
)

var ErrNoFile = errors.New("That file is no longer there")

// The files a bot sends its owner sit beside the bot folders, not inside them, where the bot writes.
func (s *Store) sentDir(bot string) string { return filepath.Join(s.state, "bot-files", bot) }

// KeepFile keeps a file bot sends and gives the id its card names it by.
func (s *Store) KeepFile(bot, name string, data []byte) (string, error) {
	id := rand.Text()
	dir := filepath.Join(s.sentDir(bot), id)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	if err := os.WriteFile(filepath.Join(dir, name), data, 0o600); err != nil {
		os.RemoveAll(dir)
		return "", err
	}
	return id, nil
}

// SentFile reads back what KeepFile kept; ids that name anything outside the bot's own are ErrNoFile.
func (s *Store) SentFile(bot, id string) (name string, data []byte, err error) {
	if _, err := s.Bot(bot); err != nil {
		return "", nil, err
	}
	if !fs.ValidPath(id) || id != path.Base(id) || id == "." {
		return "", nil, ErrNoFile
	}
	dir := filepath.Join(s.sentDir(bot), id)
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 1 || !entries[0].Type().IsRegular() {
		return "", nil, ErrNoFile
	}
	data, err = os.ReadFile(filepath.Join(dir, entries[0].Name()))
	return entries[0].Name(), data, err
}
