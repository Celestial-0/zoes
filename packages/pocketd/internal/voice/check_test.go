package voice

import (
	"context"
	"errors"
	"strings"
	"testing"
)

func TestCheckAcceptsAClaudeAiLogin(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_AUTH="+`{"loggedIn":true,"authMethod":"claude.ai","email":"a@b.c"}`)
	if err := v.Check(context.Background()); err != nil {
		t.Error(err)
	}
}

func TestCheckRefusesAnApiKeyLogin(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_AUTH="+`{"loggedIn":true,"authMethod":"api_key"}`)
	if err := v.Check(context.Background()); err == nil || !strings.Contains(err.Error(), "Claude.ai account") {
		t.Errorf("got %v", err)
	}
}

func TestCheckAsksForASignInWhenLoggedOut(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_AUTH="+`{"loggedIn":false}`)
	if err := v.Check(context.Background()); err == nil || !strings.HasPrefix(err.Error(), "Sign in to Claude Code") {
		t.Errorf("got %v", err)
	}
}

func TestCheckRefusesOutputThatIsNotJson(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_AUTH=not signed in")
	if err := v.Check(context.Background()); err == nil || !strings.Contains(err.Error(), "sign-in status") {
		t.Errorf("got %v", err)
	}
}

func TestCheckSaysWhenClaudeIsNotInstalled(t *testing.T) {
	v := New(Config{Dir: t.TempDir(), Find: func() (string, []string, error) { return "", nil, ErrNotInstalled }})
	if err := v.Check(context.Background()); !errors.Is(err, ErrNotInstalled) {
		t.Errorf("got %v", err)
	}
}

func TestCheckKeepsItsAnswerForAWhile(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_AUTH="+`{"loggedIn":true,"authMethod":"claude.ai"}`)
	if err := v.Check(context.Background()); err != nil {
		t.Fatal(err)
	}
	v.cfg.Find = func() (string, []string, error) { return "", nil, ErrNotInstalled }
	if err := v.Check(context.Background()); err != nil {
		t.Errorf("a second check within the minute asked again: %v", err)
	}
}
