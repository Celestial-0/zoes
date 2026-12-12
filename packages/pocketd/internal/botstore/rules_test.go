package botstore

import (
	"reflect"
	"strings"
	"testing"
)

// A run id is "run_" and 16 bytes from crypto/rand: 128 bits a bot can't guess.
func TestARunIDDecodesToSixteenRandomBytes(t *testing.T) {
	a, b := NewID("run_", 16), NewID("run_", 16)
	rest, ok := strings.CutPrefix(a, "run_")
	if !ok || len(rest) != 26 || rest != strings.ToLower(rest) {
		t.Fatalf("%q", a)
	}
	raw, err := idEncoding.DecodeString(strings.ToUpper(rest))
	if err != nil || len(raw) != 16 {
		t.Fatalf("%d bytes, %v", len(raw), err)
	}
	if a == b {
		t.Fatal("two ids are the same")
	}
	if id := NewID("bot_", 10); len(id) != len("bot_")+16 {
		t.Fatalf("%q", id)
	}
}

// The strictest mode wins; "settings" and a mode nobody knows count as ask, and an empty one is skipped.
func TestTheStrictestModeWins(t *testing.T) {
	for _, c := range []struct {
		in   []string
		want string
	}{
		{[]string{"full", "ask"}, "ask"},
		{[]string{"full", "auto"}, "auto"},
		{[]string{"", "full"}, "full"},
		{[]string{"edits", "", "full"}, "edits"},
		{[]string{"settings", "full"}, "ask"},
		{[]string{"bogus", "full"}, "ask"},
		{nil, "ask"},
	} {
		if got := Strictest(c.in...); got != c.want {
			t.Errorf("Strictest(%q) = %q, want %q", c.in, got, c.want)
		}
	}
}

// A run takes the bot's own identity, else the group the job came through, else its only group, else the App.
func TestTheIdentityIsTheBotsElseTheGroupItCameThroughElseItsOnlyGroupElseTheApp(t *testing.T) {
	app, own := Group{ID: "g1", GitHubIdentity: "app"}, Group{ID: "g2", GitHubIdentity: "owner"}
	for _, c := range []struct {
		bot    Bot
		via    string
		groups []Group
		want   string
	}{
		{Bot{GitHubIdentity: "app"}, "g2", []Group{app, own}, "app"},
		{Bot{}, "g2", []Group{app, own}, "owner"},
		{Bot{}, "", []Group{own}, "owner"},
		{Bot{}, "", []Group{app, own}, "app"},
		{Bot{}, "", nil, "app"},
	} {
		if got := ResolveIdentity(c.bot, c.via, c.groups); got != c.want {
			t.Errorf("%+v via %q: %q, want %q", c.bot, c.via, got, c.want)
		}
	}
}

// Narrowing keeps only the tools both lists allow; nil allows all, and nothing in common is no tool at all.
func TestNarrowingToolsKeepsOnlyWhatBothAllow(t *testing.T) {
	for _, c := range []struct{ have, want, out []string }{
		{nil, nil, nil},
		{nil, []string{"Read"}, []string{"Read"}},
		{[]string{"Read", "Bash"}, nil, []string{"Read", "Bash"}},
		{[]string{"Read", "Grep", "Bash"}, []string{"Bash", "Write", "Read"}, []string{"Read", "Bash"}},
		{[]string{"Read"}, []string{"Bash"}, []string{}},
	} {
		if got := NarrowTools(c.have, c.want); !reflect.DeepEqual(got, c.out) {
			t.Errorf("NarrowTools(%q, %q) = %#v, want %#v", c.have, c.want, got, c.out)
		}
	}
}
