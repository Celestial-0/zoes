package botstore

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"
	"unicode/utf8"
)

// MaxBotFile is the largest file a client may read or write in a bot's folder.
const MaxBotFile = 1 << 20

var (
	// ErrStaleFile refuses a write whose base is not the file's revision now: it changed since the client read it.
	ErrStaleFile = errors.New("This file changed since you opened it")
	// ErrBadPath refuses a path that isn't a file of a bot's folder a client may open, or, writing, change.
	ErrBadPath = errors.New("That isn't a file of this bot you can open here")
	// ErrLinked refuses a path inside a bot's or group's folder that is a symlink, or lies under one: a run may have
	// planted it to lead pocketd's own copy or write somewhere else.
	ErrLinked = errors.New("is a symlink, which pocketd never follows in a bot's folder")
	// errNotRegular refuses a read of something other than a regular file.
	errNotRegular = errors.New("isn't a regular file")
	// errTooLarge refuses a read of a file over the limit it was given.
	errTooLarge = errors.New("is too large")
)

// BotFile is a file of a bot's folder as a client sees it. Path uses slashes; Revision is Content's sha256 in hex,
// "" for a file not there yet.
type BotFile struct{ Path, Content, Revision string }

// Revision is the revision of a file holding body.
func Revision(body []byte) string {
	sum := sha256.Sum256(body)
	return hex.EncodeToString(sum[:])
}

// clientPath is p cleaned when it names a file a client may read: SOUL.md, one under memory/ or, read only, MEMORY.md
// (pocketd writes it from the bot's facts) or one under skills/ (a skill changes only through a draft and its
// approval). A write takes .md files only.
func clientPath(p string, write bool) (string, error) {
	p = path.Clean(strings.ReplaceAll(p, `\`, "/"))
	if p == "." || !fs.ValidPath(p) {
		return "", ErrBadPath
	}
	switch {
	case p == "SOUL.md", p == "MEMORY.md" && !write:
	case strings.HasPrefix(p, "memory/") && (!write || strings.HasSuffix(p, ".md")):
	case strings.HasPrefix(p, "skills/") && !write:
	default:
		return "", ErrBadPath
	}
	return p, nil
}

// ReadBotFile is file p of bot id's folder; one not there yet reads as empty with no revision.
func (s *Store) ReadBotFile(id, p string) (BotFile, error) {
	p, err := clientPath(p, false)
	if err != nil {
		return BotFile{}, err
	}
	if _, err := s.Bot(id); err != nil {
		return BotFile{}, err
	}
	return readBotFile(BotDir(s.state, id), p)
}

// readBotFile reads p inside dir through os.Root, so no symlink leads it out of dir.
func readBotFile(dir, p string) (BotFile, error) {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return BotFile{}, err
	}
	defer root.Close()
	name := filepath.FromSlash(p)
	info, err := root.Stat(name)
	if errors.Is(err, fs.ErrNotExist) {
		return BotFile{Path: p}, nil
	}
	if err != nil {
		return BotFile{}, err
	}
	if !info.Mode().IsRegular() || info.Size() > MaxBotFile {
		return BotFile{}, fmt.Errorf("%s isn't a text file of at most 1 MiB", p)
	}
	body, err := root.ReadFile(name)
	if err != nil {
		return BotFile{}, err
	}
	if !utf8.Valid(body) {
		return BotFile{}, fmt.Errorf("%s isn't text", p)
	}
	return BotFile{Path: p, Content: string(body), Revision: Revision(body)}, nil
}

// WriteBotFile replaces file p of bot id's folder with content when base is the revision it has now ("" for a file
// not there yet) and gives it as written. Otherwise it gives the file as it is now with ErrStaleFile, for the
// client's "Keep mine / Use theirs". A bot's run may still change the file between the check and the rename.
func (s *Store) WriteBotFile(id, p, content, base string) (BotFile, error) {
	if s.ro {
		return BotFile{}, errReadOnly
	}
	p, err := clientPath(p, true)
	if err != nil {
		return BotFile{}, err
	}
	if len(content) > MaxBotFile || !utf8.ValidString(content) {
		return BotFile{}, fmt.Errorf("%s must be text of at most 1 MiB", p)
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if _, err := s.Bot(id); err != nil {
		return BotFile{}, err
	}
	dir := BotDir(s.state, id)
	now, err := readBotFile(dir, p)
	if err != nil {
		return BotFile{}, err
	}
	if now.Revision != base {
		return now, ErrStaleFile
	}
	if err := replaceFile(dir, filepath.FromSlash(p), []byte(content)); err != nil {
		return BotFile{}, err
	}
	return BotFile{Path: p, Content: content, Revision: Revision([]byte(content))}, nil
}

// unlinked is nil when no element of name inside root, its parents or itself, is a symlink; a missing element ends
// the walk, since nothing under it exists yet. It is the one check pocketd makes before a copy or write it does on
// the owner's behalf inside a bot's or group's folder (template.save, a bot made from a template, a skill draft
// accepted, bot.file), whatever the run left there; os.Root keeps a link planted after the check inside the folder.
func unlinked(root *os.Root, name string) error {
	at := ""
	for _, part := range strings.Split(filepath.Clean(name), string(filepath.Separator)) {
		at = filepath.Join(at, part)
		info, err := root.Lstat(at)
		if errors.Is(err, fs.ErrNotExist) {
			return nil
		}
		if err != nil {
			return err
		}
		if info.Mode()&fs.ModeSymlink != 0 {
			return fmt.Errorf("%s %w", filepath.ToSlash(at), ErrLinked)
		}
	}
	return nil
}

// readPlain reads name inside dir when it is a regular file reached through no symlink: ErrLinked for a link,
// errNotRegular for anything else that isn't a regular file, fs.ErrNotExist for a file not there.
func readPlain(dir, name string) ([]byte, error) { return readPlainUpTo(dir, name, -1) }

// readPlainUpTo is readPlain for a file of at most limit bytes (any size when limit is negative); a bigger one is
// errTooLarge, found without reading it whole.
func readPlainUpTo(dir, name string, limit int64) ([]byte, error) {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	if err := unlinked(root, name); err != nil {
		return nil, err
	}
	info, err := root.Lstat(name)
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, fmt.Errorf("%s %w", filepath.ToSlash(name), errNotRegular)
	}
	if limit < 0 {
		return root.ReadFile(name)
	}
	if info.Size() > limit {
		return nil, errTooLarge
	}
	f, err := root.Open(name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	body, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err == nil && int64(len(body)) > limit {
		return nil, errTooLarge
	}
	return body, err
}

// replaceFile writes name inside dir (0600, its missing folders 0700) by one rename, so a reader never sees half of
// it. It refuses (ErrLinked) a name that is, or lies under, a symlink a run left in dir.
func replaceFile(dir, name string, body []byte) error {
	f, _, err := stageFile(dir, name, body)
	if err != nil {
		return err
	}
	return f.show()
}

// stagedFile is a file written beside its place under a temporary name: nothing reads it until show puts it in
// place by one rename, so a change can write it first and show it only once its rows commit.
type stagedFile struct{ dir, name, tmp string }

// stageFile writes body beside name inside dir (0600, its missing folders 0700) under a temporary name. It also
// gives the one path to remove if the change is dropped: the first folder on name's way it made, else the
// temporary file. It refuses (ErrLinked) a name that is, or lies under, a symlink a run left in dir, and a name
// that is something other than a regular file, which a rename could not replace.
func stageFile(dir, name string, body []byte) (stagedFile, string, error) {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return stagedFile{}, "", err
	}
	defer root.Close()
	if err := unlinked(root, name); err != nil {
		return stagedFile{}, "", err
	}
	if info, err := root.Lstat(name); err == nil && !info.Mode().IsRegular() {
		return stagedFile{}, "", fmt.Errorf("%s %w", filepath.ToSlash(name), errNotRegular)
	}
	tmp := filepath.Join(filepath.Dir(name), "."+filepath.Base(name)+".tmp-"+NewID("", 5))
	drop := filepath.Join(dir, tmp)
	at := ""
	for _, part := range strings.Split(filepath.Dir(filepath.Clean(name)), string(filepath.Separator)) {
		at = filepath.Join(at, part)
		if _, err := root.Lstat(at); errors.Is(err, fs.ErrNotExist) {
			drop = filepath.Join(dir, at)
			break
		}
	}
	if err := root.MkdirAll(filepath.Dir(name), 0o700); err != nil {
		return stagedFile{}, drop, err
	}
	if err := root.WriteFile(tmp, body, 0o600); err != nil {
		return stagedFile{}, drop, err
	}
	return stagedFile{dir: dir, name: name, tmp: tmp}, drop, nil
}

// show puts f in place by one rename, and removes its temporary file if it can't. It refuses (ErrLinked) a place a
// run turned into a symlink since f was staged.
func (f stagedFile) show() error {
	root, err := os.OpenRoot(f.dir)
	if err != nil {
		return err
	}
	defer root.Close()
	if err := unlinked(root, f.name); err != nil {
		root.Remove(f.tmp)
		return err
	}
	if err := root.Rename(f.tmp, f.name); err != nil {
		root.Remove(f.tmp)
		return err
	}
	return nil
}

// writeNew writes name inside dir (0600, its missing folders 0700) unless something is there already, which it
// keeps. It refuses (ErrLinked) a name that is, or lies under, a symlink.
func writeNew(dir, name string, body []byte) error {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return err
	}
	defer root.Close()
	if err := unlinked(root, name); err != nil {
		return err
	}
	if err := root.MkdirAll(filepath.Dir(name), 0o700); err != nil {
		return err
	}
	f, err := root.OpenFile(name, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o600)
	if errors.Is(err, fs.ErrExist) {
		return nil
	}
	if err != nil {
		return err
	}
	_, err = f.Write(body)
	return errors.Join(err, f.Close())
}
