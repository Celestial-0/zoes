package wsserver

import (
	"errors"
	"path/filepath"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/secrets"
	"pocketd/internal/statedb/dbtest"
)

// What another computer lends its bot goes when the bot's Home chat here closes, not when a worker does, nor a chat a
// newer Home already replaced.
func TestLentSecretsGoWhenTheBotsHomeChatCloses(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	store := botstore.Open(db, t.TempDir(), func(string) error { return nil })
	b, err := store.CreateBot(botstore.Bot{Name: "CI", Host: "mac-1"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	run := func(spec botstore.RunSpec, terminal, agent string) botstore.Run {
		r, err := store.NewRun(spec, "sid-"+agent, 1)
		if err != nil {
			t.Fatal(err)
		}
		if err := store.Bind(r.ID, terminal, agent); err != nil {
			t.Fatal(err)
		}
		return r
	}
	chat := botstore.RunSpec{BotID: b.ID, Kind: botstore.KindChat, Approver: botstore.Owner}
	old := run(chat, "t-old", "old")
	run(chat, "t-home", "home")
	run(botstore.RunSpec{BotID: b.ID, Kind: botstore.KindWorker, Parent: old.ID}, "t-worker", "worker")
	if err := store.SetBotTerminal(b.ID, "t-home"); err != nil {
		t.Fatal(err)
	}
	s := &Server{Bots: store, Lent: &secrets.Lent{}}
	item := lentPrefix(b.ID) + "gh/token"
	s.Lent.Lend(lentPrefix(b.ID), map[string]string{item: "x"})

	for _, session := range []string{"old", "worker", "nobody"} {
		s.DropLent(session)
		if _, err := s.Lent.Get(item); err != nil {
			t.Fatalf("closing %s dropped the Home's secret", session)
		}
	}
	s.DropLent("home")
	if v, err := s.Lent.Get(item); !errors.Is(err, secrets.ErrNotFound) {
		t.Fatalf("after its Home closed: %q, %v", v, err)
	}
}
