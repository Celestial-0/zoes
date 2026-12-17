package mcp

import (
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/orch"
)

func TestATokenSurvivesAPocketdRestart(t *testing.T) {
	path := filepath.Join(t.TempDir(), "orchestrator.db")
	store, err := orch.OpenPath(path)
	if err != nil {
		t.Fatal(err)
	}
	token, err := NewTokens(store).Issue("t1", "claude")
	if err != nil {
		t.Fatal(err)
	}
	store.Close()

	store, err = orch.OpenPath(path)
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	g, err := NewTokens(store).Resolve(token)
	if err != nil || g.Terminal != "t1" || g.Agent != "claude" {
		t.Fatalf("after a restart: %+v, %v", g, err)
	}
}

func TestAFreshTokenForATerminalRevokesItsOlderOnes(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	tokens := NewTokens(store)
	old, _ := tokens.Issue("t1", "claude")
	other, _ := tokens.Issue("t2", "claude")
	fresh, err := tokens.Issue("t1", "claude")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := tokens.Resolve(old); err != ErrBadToken {
		t.Errorf("the older token of a restored terminal still works: %v", err)
	}
	if _, err := tokens.Resolve(fresh); err != nil {
		t.Errorf("the fresh token: %v", err)
	}
	if _, err := tokens.Resolve(other); err != nil {
		t.Errorf("another terminal's token: %v", err)
	}
}

func TestAnAddedTokenKeepsTheOlderOnesUntilTheTerminalIsRevokedOrReissued(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	tokens := NewTokens(store)
	old, _ := tokens.Issue("t1", "codex")
	added, err := tokens.Add("t1", "codex")
	if err != nil {
		t.Fatal(err)
	}
	for name, token := range map[string]string{"older": old, "added": added} {
		if _, err := tokens.Resolve(token); err != nil {
			t.Errorf("the %s token: %v", name, err)
		}
	}

	tokens.Revoke("t1")
	for name, token := range map[string]string{"older": old, "added": added} {
		if _, err := tokens.Resolve(token); err != ErrBadToken {
			t.Errorf("the %s token after a revoke: %v", name, err)
		}
	}

	old, _ = tokens.Issue("t1", "codex")
	added, _ = tokens.Add("t1", "codex")
	tokens.Issue("t1", "codex")
	for name, token := range map[string]string{"older": old, "added": added} {
		if _, err := tokens.Resolve(token); err != ErrBadToken {
			t.Errorf("the %s token after a fresh issue: %v", name, err)
		}
	}
}

func TestALiveSessionsTokenOutlastsADayIdleWhileAClosedOnesExpires(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	tokens := NewTokens(store)
	tokens.Live = func(terminal string) bool { return terminal == "live" }
	live, _ := tokens.Issue("live", "claude")
	gone, _ := tokens.Issue("gone", "claude")
	start := time.Now()
	tokens.now = func() time.Time { return start.Add(IdleExpiry + time.Hour) }
	if _, err := tokens.Resolve(live); err != nil {
		t.Errorf("a live session's token after a day idle: %v", err)
	}
	if _, err := tokens.Resolve(gone); err != ErrBadToken {
		t.Errorf("a closed session's token after a day idle still works: %v", err)
	}
	tokens.now = func() time.Time { return start.Add(IdleExpiry + 2*time.Hour) }
	if _, err := tokens.Resolve(live); err != nil {
		t.Errorf("a live session's token an hour after its renewal: %v", err)
	}
}

func TestATokenThatExpiredComesBackWhileItsSessionIsLive(t *testing.T) {
	store, err := orch.OpenPath(filepath.Join(t.TempDir(), "orchestrator.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	tokens := NewTokens(store)
	live := false
	tokens.Live = func(string) bool { return live }
	token, _ := tokens.Issue("t1", "claude")
	start := time.Now()
	tokens.now = func() time.Time { return start.Add(IdleExpiry + time.Hour) }
	if _, err := tokens.Resolve(token); err != ErrBadToken {
		t.Fatalf("a day idle with no live session: %v", err)
	}
	live = true
	if _, err := tokens.Resolve(token); err != nil {
		t.Errorf("once its session is live: %v", err)
	}
	stale := token
	if token, _ = tokens.Issue("t1", "claude"); token == stale {
		t.Fatal("same token issued twice")
	}
	if _, err := tokens.Resolve(stale); err != ErrBadToken {
		t.Errorf("a revoked token of a live session still works: %v", err)
	}
}
