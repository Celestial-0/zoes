package main

import (
	"errors"
	"io"
	"strings"
	"testing"
)

func TestGitCredentialGetAnswersWithTheReposAppToken(t *testing.T) {
	var asked []string
	token := func(repo string) (string, error) {
		asked = append(asked, repo)
		return "ghs_abc", nil
	}
	var out strings.Builder
	in := "protocol=https\nhost=github.com\npath=o/r.git\n\n"
	if err := credential("get", strings.NewReader(in), &out, io.Discard, token); err != nil {
		t.Fatal(err)
	}
	if out.String() != "username=x-access-token\npassword=ghs_abc\n" {
		t.Errorf("out = %q", out.String())
	}
	if len(asked) != 1 || asked[0] != "o/r" {
		t.Errorf("asked = %q", asked)
	}
}

func TestGitCredentialIgnoresStoreEraseAndOtherHosts(t *testing.T) {
	token := func(string) (string, error) { return "ghs_abc", nil }
	for _, c := range []struct{ action, in string }{
		{"store", "protocol=https\nhost=github.com\npath=o/r.git\nusername=x-access-token\npassword=ghs_abc\n"},
		{"erase", "protocol=https\nhost=github.com\npath=o/r.git\n"},
		{"get", "protocol=https\nhost=gitlab.com\npath=o/r.git\n"},
		{"get", "protocol=http\nhost=github.com\npath=o/r.git\n"},
		{"get", "protocol=https\nhost=github.com\n"},
	} {
		var out strings.Builder
		if err := credential(c.action, strings.NewReader(c.in), &out, io.Discard, token); err != nil || out.Len() != 0 {
			t.Errorf("%s %q: out = %q, %v", c.action, c.in, out.String(), err)
		}
	}
}

func TestGitCredentialPrintsNothingWhenPocketdHasNoTokenToGive(t *testing.T) {
	var out, errOut strings.Builder
	in := "protocol=https\nhost=github.com\npath=o/r.git\n"
	err := credential("get", strings.NewReader(in), &out, &errOut, func(string) (string, error) { return "", nil })
	if err != nil || out.Len() != 0 || errOut.Len() != 0 {
		t.Errorf("out = %q, stderr = %q, %v", out.String(), errOut.String(), err)
	}
}

func TestGitCredentialPrintsWhyPocketdRefusedTheTokenAndFails(t *testing.T) {
	var out, errOut strings.Builder
	in := "protocol=https\nhost=github.com\npath=o/r.git\n"
	refused := errors.New("session t1 is no bot, so it has no GitHub App credentials")
	err := credential("get", strings.NewReader(in), &out, &errOut, func(string) (string, error) { return "", refused })
	if !errors.Is(err, refused) {
		t.Errorf("err = %v, want the refusal", err)
	}
	if out.Len() != 0 {
		t.Errorf("out = %q, want nothing", out.String())
	}
	if !strings.Contains(errOut.String(), refused.Error()) {
		t.Errorf("stderr = %q, want the refusal in it", errOut.String())
	}
}
