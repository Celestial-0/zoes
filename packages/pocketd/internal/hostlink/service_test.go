package hostlink

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/statedb/dbtest"
)

func linkService(t *testing.T) *Service {
	t.Helper()
	dir := t.TempDir()
	return New(dbtest.Open(t, filepath.Join(dir, "pocketd.db")), filepath.Join(dir, "zoes"), filepath.Join(dir, "ssh"))
}

func TestALinkKeyStaysOnTheHostThatMadeIt(t *testing.T) {
	s := linkService(t)
	pub, err := s.Key(t.Context(), "link-one")
	if err != nil || !strings.HasPrefix(pub, "ssh-ed25519 ") {
		t.Fatalf("public key %q: %v", pub, err)
	}
	info, err := os.Stat(s.key("link-one"))
	if err != nil || info.Mode().Perm() != 0600 {
		t.Fatalf("private key permissions %v: %v", info, err)
	}
	again, err := s.Key(t.Context(), "link-one")
	if err != nil || pub != again {
		t.Fatalf("a retry changed the key: %q: %v", again, err)
	}
	for _, id := range []string{"", "../escape", "a/b", "-option", "x\ncommand"} {
		if _, err := s.Key(t.Context(), id); err == nil {
			t.Errorf("accepted key id %q", id)
		}
	}
}

func TestAReplacedPublicKeyFileCannotExportPrivateMaterial(t *testing.T) {
	s := linkService(t)
	if _, err := s.Key(t.Context(), "link-one"); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(s.key("link-one")+".pub", []byte("PRIVATE MATERIAL"), 0600); err != nil {
		t.Fatal(err)
	}
	if public, err := s.Key(t.Context(), "link-one"); err == nil || public != "" {
		t.Fatalf("exported %q: %v", public, err)
	}
}

func TestOnlyThePublicKeyBlobLeavesTheSource(t *testing.T) {
	s := linkService(t)
	public, err := s.Key(t.Context(), "link-one")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(s.key("link-one")+".pub", []byte(public+" private material in a comment"), 0600); err != nil {
		t.Fatal(err)
	}
	got, err := s.Key(t.Context(), "link-one")
	if err != nil || got != public {
		t.Fatalf("public key %q: %v", got, err)
	}
}

func TestEveryInstalledLinkKeyIsRestrictedAndRevocationPreservesOtherKeys(t *testing.T) {
	s := linkService(t)
	pub, err := s.Key(t.Context(), "link-one")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(s.sshDir, 0700); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(s.sshDir, "authorized_keys")
	spare := "ssh-ed25519 unrelated-user-key\n"
	if err := os.WriteFile(path, []byte(spare), 0600); err != nil {
		t.Fatal(err)
	}
	c := Config{Action: "accept", ID: "link-one", SourceID: "vps1", TargetID: "vps2", PublicKey: pub}
	if _, err := s.Configure(t.Context(), c, "owner:test"); err != nil {
		t.Fatal(err)
	}
	data, _ := os.ReadFile(path)
	if !strings.HasPrefix(string(data), spare+"restrict,command=\"") || !strings.Contains(string(data), "link serve link-one") {
		t.Fatalf("unrestricted line: %s", data)
	}
	c.PublicKey = pub + "\nssh-ed25519 injected"
	if _, err := s.Configure(t.Context(), c, "owner:test"); err == nil {
		t.Fatal("installed an injected authorized_keys line")
	}
	if err := s.Revoke("link-one", "owner:test"); err != nil {
		t.Fatal(err)
	}
	data, _ = os.ReadFile(path)
	if string(data) != spare {
		t.Fatalf("revocation changed unrelated keys: %s", data)
	}
}

func TestALinkExpiresAfterThirtyDaysUnusedAndCannotBeRevivedByARequest(t *testing.T) {
	s := linkService(t)
	if err := s.Save(Record{ID: "link-one", SourceID: "vps1", TargetID: "vps2", Role: "in", Enabled: true, LastUsed: time.Now().Add(-IdleExpiry - time.Second).UnixMilli()}, "owner:test"); err != nil {
		t.Fatal(err)
	}
	s.Task = func(context.Context, Record, Request) (Reply, error) {
		t.Fatal("an expired link reached task logic")
		return Reply{}, nil
	}
	if _, err := s.Handle(t.Context(), "link-one", Request{Verb: "start", TaskID: "task"}); err == nil {
		t.Fatal("expired link worked")
	}
	r, _ := s.Get("link-one")
	if r.LastUsed > time.Now().Add(-IdleExpiry).UnixMilli() {
		t.Fatal("request revived an expired link")
	}
}

func TestRevokingALinkCancelsAnOpenRequestAndRefusesTheNextOne(t *testing.T) {
	s := linkService(t)
	if err := s.Save(Record{ID: "link-one", SourceID: "vps1", TargetID: "vps2", Role: "in", Enabled: true, LastUsed: time.Now().UnixMilli()}, "owner:test"); err != nil {
		t.Fatal(err)
	}
	started := make(chan struct{})
	s.Task = func(ctx context.Context, _ Record, _ Request) (Reply, error) {
		close(started)
		<-ctx.Done()
		return Reply{}, ctx.Err()
	}
	done := make(chan error, 1)
	go func() {
		_, err := s.Handle(t.Context(), "link-one", Request{Verb: "follow", TaskID: "task"})
		done <- err
	}()
	<-started
	if err := s.Revoke("link-one", "owner:test"); err != nil {
		t.Fatal(err)
	}
	if err := <-done; err == nil {
		t.Fatal("open request survived revocation")
	}
	if _, err := s.Handle(t.Context(), "link-one", Request{Verb: "follow", TaskID: "task"}); err == nil {
		t.Fatal("revoked link worked again")
	}
}

func TestALinkCannotServeOtherVerbsOrUseTheMacAsEitherEnd(t *testing.T) {
	s := linkService(t)
	if err := s.Save(Record{ID: "link-one", SourceID: "vps1", TargetID: "vps2", Role: "in", Enabled: true, LastUsed: time.Now().UnixMilli()}, "owner:test"); err != nil {
		t.Fatal(err)
	}
	s.Task = func(context.Context, Record, Request) (Reply, error) {
		t.Error("an unknown verb reached task logic")
		return Reply{}, nil
	}
	for _, verb := range []string{"exec", "fs.read", "agent.list", "key", ""} {
		if _, err := s.Handle(t.Context(), "link-one", Request{Verb: verb, TaskID: "task"}); err == nil {
			t.Errorf("accepted %q", verb)
		}
	}
	for _, c := range []Config{
		{Action: "accept", ID: "link-one", SourceID: "", TargetID: "vps2"},
		{Action: "connect", ID: "link-one", SourceID: "vps1", TargetID: ""},
		{Action: "connect", ID: "link-one", SourceID: "vps1", TargetID: "vps1"},
	} {
		if _, err := s.Configure(t.Context(), c, "owner:test"); err == nil {
			t.Fatalf("accepted a link to the Mac or itself: %+v", c)
		}
	}
}

func TestARequestThatFinishedDuringRevocationCannotReturnSuccess(t *testing.T) {
	s := linkService(t)
	if err := s.Save(Record{ID: "link-one", SourceID: "vps1", TargetID: "vps2", Role: "in", Enabled: true, LastUsed: time.Now().UnixMilli()}, "owner:test"); err != nil {
		t.Fatal(err)
	}
	started, finish := make(chan struct{}), make(chan struct{})
	s.Task = func(context.Context, Record, Request) (Reply, error) {
		close(started)
		<-finish
		return Reply{Done: true}, nil
	}
	done := make(chan error, 1)
	go func() {
		_, err := s.Handle(t.Context(), "link-one", Request{Verb: "follow", TaskID: "task"})
		done <- err
	}()
	<-started
	if err := s.Revoke("link-one", "owner:test"); err != nil {
		t.Fatal(err)
	}
	close(finish)
	if err := <-done; err == nil {
		t.Fatal("a revoked request returned success")
	}
}
