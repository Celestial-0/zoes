// Package secrets keeps what pocketd must not write where a bot or a backup reads it in the clear: connector
// sign-ins (decision 25). It uses the OS keyring where one answers (Keychain on macOS, the Secret Service on Linux
// with a session bus, Credential Manager on Windows), and otherwise state/secrets.json, mode 0600 and unencrypted.
package secrets

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"log"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"time"

	gokeyring "github.com/zalando/go-keyring"

	"pocketd/internal/atomicfile"
)

// Service is the keyring service every pocketd secret is filed under; the item is the account.
const Service = "anywhere-pocketd"

// ErrNotFound is a secret that was never set or was deleted.
var ErrNotFound = errors.New("secrets: no such secret")

// Store holds secrets by item name.
type Store interface {
	Get(item string) (string, error)
	Set(item, value string) error
	// Delete removes item; one that isn't there is no error.
	Delete(item string) error
	// Encrypted is false for the file fallback: a form then says "stored unencrypted on this host".
	Encrypted() bool
}

// keyring is the three calls the store makes of an OS keyring; tests give a map.
type keyring struct {
	get func(service, user string) (string, error)
	set func(service, user, value string) error
	del func(service, user string) error
}

// errNotFoundInKeyring is what the system keyring answers for a missing item.
var errNotFoundInKeyring = gokeyring.ErrNotFound

var system = keyring{get: gokeyring.Get, set: gokeyring.Set, del: gokeyring.Delete}

// probeItem is read once to learn whether a Linux session bus has a Secret Service behind it.
const probeItem = "probe"

// probeLimit is how long that read may take: a locked collection can wait on an unlock prompt no one sees.
const probeLimit = 2 * time.Second

// Open is the secret store for the pocketd whose state folder is state.
func Open(state string) Store { return openWithin(state, runtime.GOOS, os.Getenv, system, probeLimit) }

func open(state, goos string, getenv func(string) string, kr keyring) Store {
	return openWithin(state, goos, getenv, kr, probeLimit)
}

func openWithin(state, goos string, getenv func(string) string, kr keyring, limit time.Duration) Store {
	if answers(goos, getenv, kr, limit) {
		return keyringStore{kr}
	}
	path := filepath.Join(state, "secrets.json")
	warnOnce.Do(func() {
		log.Printf("secrets: no OS keyring answers on this host; connector secrets are kept UNENCRYPTED in %s (mode 0600)", path)
	})
	return &fileStore{path: path}
}

var warnOnce sync.Once

// answers is whether goos has a keyring pocketd can use: always on macOS and Windows; on Linux and the BSDs only
// when a session bus is set and its Secret Service replies within limit.
func answers(goos string, getenv func(string) string, kr keyring, limit time.Duration) bool {
	switch goos {
	case "darwin", "windows":
		return true
	case "linux", "freebsd", "openbsd", "netbsd", "dragonfly":
		if getenv("DBUS_SESSION_BUS_ADDRESS") == "" || kr.get == nil {
			return false
		}
		done := make(chan error, 1)
		go func() {
			_, err := kr.get(Service, probeItem)
			done <- err
		}()
		select {
		case err := <-done:
			return err == nil || errors.Is(err, errNotFoundInKeyring)
		case <-time.After(limit):
			return false
		}
	}
	return false
}

type keyringStore struct{ kr keyring }

func (k keyringStore) Get(item string) (string, error) {
	v, err := k.kr.get(Service, item)
	if errors.Is(err, errNotFoundInKeyring) {
		return "", ErrNotFound
	}
	return v, err
}

func (k keyringStore) Set(item, value string) error { return k.kr.set(Service, item, value) }

func (k keyringStore) Delete(item string) error {
	if err := k.kr.del(Service, item); err != nil && !errors.Is(err, errNotFoundInKeyring) {
		return err
	}
	return nil
}

func (keyringStore) Encrypted() bool { return true }

// fileStore is state/secrets.json: one JSON object of item to value, rewritten whole on each change.
type fileStore struct {
	path string
	mu   sync.Mutex
}

func (f *fileStore) read() (map[string]string, error) {
	raw, err := os.ReadFile(f.path)
	if errors.Is(err, fs.ErrNotExist) {
		return map[string]string{}, nil
	}
	if err != nil {
		return nil, err
	}
	out := map[string]string{}
	if err := json.Unmarshal(raw, &out); err != nil {
		return nil, fmt.Errorf("secrets: %s is damaged: %w", f.path, err)
	}
	return out, nil
}

func (f *fileStore) write(m map[string]string) error {
	if err := os.MkdirAll(filepath.Dir(f.path), 0o700); err != nil {
		return err
	}
	raw, err := json.Marshal(m)
	if err != nil {
		return err
	}
	return atomicfile.Write(f.path, raw, 0o600)
}

func (f *fileStore) Get(item string) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	m, err := f.read()
	if err != nil {
		return "", err
	}
	v, ok := m[item]
	if !ok {
		return "", ErrNotFound
	}
	return v, nil
}

func (f *fileStore) Set(item, value string) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	m, err := f.read()
	if err != nil {
		return err
	}
	m[item] = value
	return f.write(m)
}

func (f *fileStore) Delete(item string) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	m, err := f.read()
	if err != nil {
		return err
	}
	if _, ok := m[item]; !ok {
		return nil
	}
	delete(m, item)
	return f.write(m)
}

func (*fileStore) Encrypted() bool { return false }
