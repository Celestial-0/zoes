package main

import (
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/devices"
	"pocketd/internal/statedb/dbtest"
)

func legacyStore(t *testing.T) *devices.Store {
	t.Helper()
	s, err := devices.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), "old-token")
	if err != nil {
		t.Fatal(err)
	}
	return s
}

func TestServeStartsTheGraceAndKeepsTheLegacyDeviceUntilItEnds(t *testing.T) {
	s := legacyStore(t)
	if err := endGrace(s, func(id, _ string) { t.Errorf("closed %s", id) }); err != nil {
		t.Fatal(err)
	}
	if list := s.List(); list[0].GraceEndsAt < time.Now().Add(devices.Grace-time.Minute).UnixMilli() {
		t.Fatalf("%+v", list[0])
	}
	if _, ok := s.Lookup("old-token"); !ok {
		t.Fatal("the old token stopped working in its grace")
	}
}

func TestServeAfterTheGraceForgetsTheLegacyDeviceAndClosesItsSockets(t *testing.T) {
	s := legacyStore(t)
	s.StartGrace(time.Now().Add(-devices.Grace))
	var closed []string
	if err := endGrace(s, func(id, reason string) { closed = append(closed, id+" "+reason) }); err != nil {
		t.Fatal(err)
	}
	if len(closed) != 1 || closed[0] != "legacy revoked" || s.Has(devices.LegacyID) {
		t.Fatalf("closed %v, has legacy %v", closed, s.Has(devices.LegacyID))
	}
}

func TestServeClosesTheLegacySocketsEvenWhenForgettingTheDeviceFailsToSave(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	s, err := devices.Open(db, "old-token")
	if err != nil {
		t.Fatal(err)
	}
	s.StartGrace(time.Now().Add(-devices.Grace))
	db.Close()
	var closed []string
	if err := endGrace(s, func(id, reason string) { closed = append(closed, id+" "+reason) }); err != nil {
		t.Fatal(err)
	}
	if len(closed) != 1 || closed[0] != "legacy revoked" {
		t.Fatalf("closed %v", closed)
	}
	if _, ok := s.Lookup("old-token"); ok {
		t.Fatal("the old token works after its grace")
	}
}

func TestAWakeIsSentToALiveHomeChatOnlyWhenItsAccessIsAtLeastTheModeThatChatRunsAt(t *testing.T) {
	ask, full := botstore.Bot{Access: "ask"}, botstore.Bot{Access: "full"}
	chatAt := func(mode string) *botstore.Run { return &botstore.Run{EffectiveMode: mode} }
	for _, c := range []struct {
		name   string
		access string
		bot    botstore.Bot
		live   *botstore.Run
		want   bool
	}{
		{"no chat, a wake as broad as the bot", "ask", ask, nil, true},
		{"no chat, a wake narrower than the bot", "ask", full, nil, false},
		{"a chat that started at full, the bot now ask, an ask wake", "ask", ask, chatAt("full"), false},
		{"the same chat, a full wake", "full", ask, chatAt("full"), true},
		{"a chat at ask, the bot now full, an auto wake", "auto", full, chatAt("ask"), false},
		{"a wake that settings leave to the agent", "", ask, chatAt("full"), true},
	} {
		if got := homeKeepsWithin(c.access, c.bot, c.live); got != c.want {
			t.Errorf("%s: %v, want %v", c.name, got, c.want)
		}
	}
}
