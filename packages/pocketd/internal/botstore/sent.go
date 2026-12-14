package botstore

import (
	"crypto/rand"
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"
	"unicode"
)

var ErrNoFile = errors.New("That file is no longer there")

// The files a bot sends its owner sit beside the bot folders, not inside them, where the bot writes.
func (s *Store) sentDir(bot string) string { return FilesDir(s.state, bot) }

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
	file, err := s.FilePath(bot, id)
	if err != nil {
		return "", nil, err
	}
	data, err = os.ReadFile(file)
	return filepath.Base(file), data, err
}

// MaxOwnerFile is the most a file the owner sends a bot may hold, as in any other chat.
const MaxOwnerFile = 20 << 20

// PutFile keeps a file the owner sends bot under id, which its client chose. One already there stays, so a file sent
// again after a reconnect is the same file.
func (s *Store) PutFile(bot, id, name string, data []byte) error {
	if _, err := s.Bot(bot); err != nil {
		return err
	}
	if !validFile(id) {
		return ErrNoFile
	}
	name = filepath.Base(strings.ReplaceAll(name, "\\", "/"))
	// On Windows IsLocal also refuses a ":", which names a stream of the file there, and device names as NUL.
	if name == "." || !filepath.IsLocal(name) || strings.ContainsFunc(name, unicode.IsControl) {
		return errors.New("That file has no name to keep it under")
	}
	dir := filepath.Join(s.sentDir(bot), id)
	if _, err := os.Stat(dir); err == nil {
		return nil
	}
	if err := os.MkdirAll(s.sentDir(bot), 0o700); err != nil {
		return err
	}
	// Written aside, so the id never names half a file.
	tmp, err := os.MkdirTemp(s.sentDir(bot), ".put-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	if err := os.WriteFile(filepath.Join(tmp, name), data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, dir)
}

// validFile leaves out the names of PutFile's half-written files.
func validFile(id string) bool {
	return fs.ValidPath(id) && id == path.Base(id) && !strings.HasPrefix(id, ".")
}

// FilePath is where file id of bot's is on this computer.
func (s *Store) FilePath(bot, id string) (string, error) {
	if !validFile(id) {
		return "", ErrNoFile
	}
	dir := filepath.Join(s.sentDir(bot), id)
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 1 || !entries[0].Type().IsRegular() {
		return "", ErrNoFile
	}
	return filepath.Join(dir, entries[0].Name()), nil
}

// FilesDir is the folder of the files bot and its owner sent each other, which the bot may read.
func FilesDir(state, bot string) string { return filepath.Join(state, "bot-files", bot) }
