package secrets

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"testing"
	"time"
)

// memKeyring is a keyring that answers from a map, counting the calls it got.
type memKeyring struct {
	items map[string]string
	calls int
}

func (m *memKeyring) funcs() keyring {
	return keyring{
		get: func(svc, user string) (string, error) {
			m.calls++
			v, ok := m.items[svc+"/"+user]
			if !ok {
				return "", errNotFoundInKeyring
			}
			return v, nil
		},
		set: func(svc, user, v string) error { m.calls++; m.items[svc+"/"+user] = v; return nil },
		del: func(svc, user string) error {
			m.calls++
			if _, ok := m.items[svc+"/"+user]; !ok {
				return errNotFoundInKeyring
			}
			delete(m.items, svc+"/"+user)
			return nil
		},
	}
}

func env(vars map[string]string) func(string) string { return func(k string) string { return vars[k] } }

func TestASecretSurvivesInAFileOnlyItsUserCanRead(t *testing.T) {
	state := t.TempDir()
	s := open(state, "linux", env(nil), (&memKeyring{items: map[string]string{}}).funcs())
	if s.Encrypted() {
		t.Fatal("a Linux host with no session bus says its secrets are encrypted")
	}
	if err := s.Set("connector/bot_a/linear/TOKEN", "lin_123"); err != nil {
		t.Fatal(err)
	}
	again := open(state, "linux", env(nil), (&memKeyring{items: map[string]string{}}).funcs())
	if v, err := again.Get("connector/bot_a/linear/TOKEN"); err != nil || v != "lin_123" {
		t.Fatalf("Get = %q, %v; want the value set before", v, err)
	}
	path := filepath.Join(state, "secrets.json")
	info, err := os.Stat(path)
	if err != nil || runtime.GOOS != "windows" && info.Mode().Perm() != 0o600 {
		t.Fatalf("secrets.json: %v, mode %v; want 0600", err, info.Mode())
	}
	var on map[string]string
	raw, _ := os.ReadFile(path)
	if json.Unmarshal(raw, &on) != nil || on["connector/bot_a/linear/TOKEN"] != "lin_123" {
		t.Fatalf("secrets.json = %s", raw)
	}
}

func TestAMissingSecretIsNotFoundAndDeletingItIsNoError(t *testing.T) {
	for name, s := range map[string]Store{
		"file":    open(t.TempDir(), "linux", env(nil), (&memKeyring{items: map[string]string{}}).funcs()),
		"keyring": open(t.TempDir(), "darwin", env(nil), (&memKeyring{items: map[string]string{}}).funcs()),
	} {
		if _, err := s.Get("connector/bot_a/x/K"); !errors.Is(err, ErrNotFound) {
			t.Errorf("%s: Get of nothing = %v, want ErrNotFound", name, err)
		}
		if err := s.Delete("connector/bot_a/x/K"); err != nil {
			t.Errorf("%s: Delete of nothing = %v, want nil", name, err)
		}
		if err := s.Set("connector/bot_a/x/K", "v"); err != nil {
			t.Fatal(err)
		}
		if err := s.Delete("connector/bot_a/x/K"); err != nil {
			t.Fatal(err)
		}
		if _, err := s.Get("connector/bot_a/x/K"); !errors.Is(err, ErrNotFound) {
			t.Errorf("%s: Get after Delete = %v, want ErrNotFound", name, err)
		}
	}
}

func TestAMacKeepsSecretsInTheKeychainAndWritesNoFile(t *testing.T) {
	state := t.TempDir()
	kr := &memKeyring{items: map[string]string{}}
	s := open(state, "darwin", env(nil), kr.funcs())
	if !s.Encrypted() {
		t.Fatal("the Keychain store says it is unencrypted")
	}
	if err := s.Set("connector/bot_a/linear/TOKEN", "lin_123"); err != nil {
		t.Fatal(err)
	}
	if kr.items[Service+"/connector/bot_a/linear/TOKEN"] != "lin_123" {
		t.Fatalf("keyring = %v", kr.items)
	}
	if _, err := os.Stat(filepath.Join(state, "secrets.json")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("secrets.json exists on a Mac: %v", err)
	}
}

func TestLinuxUsesTheSecretServiceOnlyWhenASessionBusAnswers(t *testing.T) {
	bus := env(map[string]string{"DBUS_SESSION_BUS_ADDRESS": "unix:path=/run/user/1000/bus"})
	answers := &memKeyring{items: map[string]string{}}
	if s := open(t.TempDir(), "linux", bus, answers.funcs()); !s.Encrypted() || answers.calls == 0 {
		t.Fatalf("a bus whose service answers: encrypted %v after %d probes; want the keyring", s.Encrypted(), answers.calls)
	}
	broken := keyring{get: func(string, string) (string, error) {
		return "", errors.New("org.freedesktop.secrets was not provided")
	}}
	if s := open(t.TempDir(), "linux", bus, broken); s.Encrypted() {
		t.Fatal("a bus with no Secret Service picked the keyring")
	}
	silent := keyring{get: func(string, string) (string, error) { time.Sleep(time.Minute); return "", nil }}
	start := time.Now()
	if s := openWithin(t.TempDir(), "linux", bus, silent, 50*time.Millisecond); s.Encrypted() || time.Since(start) > 5*time.Second {
		t.Fatalf("a service that never answers: encrypted %v after %v; want the file, fast", s.Encrypted(), time.Since(start))
	}
	none := &memKeyring{items: map[string]string{}}
	if s := open(t.TempDir(), "linux", env(nil), none.funcs()); s.Encrypted() || none.calls != 0 {
		t.Fatalf("no bus: encrypted %v after %d probes; want the file and no probe", s.Encrypted(), none.calls)
	}
}
