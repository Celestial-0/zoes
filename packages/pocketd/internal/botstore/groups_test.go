package botstore

import (
	"database/sql"
	"errors"
	"reflect"
	"testing"
)

func ptr[T any](v T) *T { return &v }

// A group is checked by one set of rules whether it is made on its own or inside another write's transaction.
func TestAGroupIsCheckedThroughTheTransactionThatMakesIt(t *testing.T) {
	f := newStore(t)
	taken, err := f.s.CreateGroup(Group{Name: "Crew"}, nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	err = f.s.inTx(func(tx *sql.Tx) error {
		g, err := prepareGroup(tx, Group{Name: " Desk "}, 2)
		if err != nil || g.Name != "Desk" || g.GitHubIdentity != IdentityApp || g.Folder != "groups/"+g.ID || g.CreatedAt != 2 {
			t.Fatalf("prepared = %+v, %v", g, err)
		}
		if _, err := prepareGroup(tx, Group{ID: taken.ID, Name: "Again"}, 2); err == nil {
			t.Fatal("a group id already taken passed")
		}
		if _, err := prepareGroup(tx, Group{Name: "Mine", GitHubIdentity: "someone"}, 2); err == nil {
			t.Fatal("an unknown identity passed")
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

// Members that are replaced keep the new order.
func TestAGroupsMembersAreReplacedInOrder(t *testing.T) {
	f := newStore(t)
	a, b, c := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"}), f.bot(t, Bot{Name: "C"})
	g := f.group(t, Group{Name: "House"}, a, b)

	got, _, err := f.s.UpdateGroup(g.ID, GroupPatch{Members: ptr([]string{c.ID, b.ID})})
	if err != nil {
		t.Fatal(err)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"C", "B"}) {
		t.Fatal(names(ms))
	}
	if back, _ := f.s.Group(g.ID); !reflect.DeepEqual(back, got) {
		t.Fatalf("read back %+v, returned %+v", back, got)
	}
}

// A change naming a bot twice or a bot that isn't there is refused and changes nothing.
func TestAGroupChangeNamingABotTwiceOrAnUnknownBotChangesNothing(t *testing.T) {
	f := newStore(t)
	a, b := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"})
	g := f.group(t, Group{Name: "House"}, a, b)

	for name, p := range map[string]GroupPatch{
		"twice":    {Members: ptr([]string{a.ID, a.ID})},
		"unknown":  {Members: ptr([]string{a.ID, "bot_nope"})},
		"no name":  {Name: ptr("  ")},
		"identity": {GitHubIdentity: ptr("mine")},
	} {
		if _, _, err := f.s.UpdateGroup(g.ID, p); err == nil {
			t.Fatalf("%s: accepted", name)
		}
	}
	if _, _, err := f.s.UpdateGroup(g.ID, GroupPatch{Members: ptr([]string{a.ID, "bot_nope"})}); !errors.Is(err, ErrUnknownMember) {
		t.Fatal(err)
	}
	if _, _, err := f.s.UpdateGroup("grp_nope", GroupPatch{Name: ptr("X")}); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
	if back, _ := f.s.Group(g.ID); !reflect.DeepEqual(back, g) {
		t.Fatalf("changed to %+v", back)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"A", "B"}) {
		t.Fatal(names(ms))
	}

	if err := f.s.CheckRoster([]string{a.ID, b.ID}); err != nil {
		t.Fatal(err)
	}
	if err := f.s.CheckRoster([]string{a.ID, a.ID}); err == nil {
		t.Fatal("a bot listed twice passed")
	}
	if err := f.s.CheckRoster([]string{a.ID, "bot_nope"}); !errors.Is(err, ErrUnknownMember) {
		t.Fatal(err)
	}
}

// A change says whose roster it changed: every member before and after for a new name or members; nobody for
// the GitHub identity alone, which only new runs read.
func TestAGroupChangeTellsWhichBotsRosterChanged(t *testing.T) {
	f := newStore(t)
	a, b, c := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"}), f.bot(t, Bot{Name: "C"})
	g := f.group(t, Group{Name: "House"}, a, b)

	if got, touched, err := f.s.UpdateGroup(g.ID, GroupPatch{GitHubIdentity: ptr(IdentityOwner)}); err != nil || touched != nil || got.GitHubIdentity != IdentityOwner {
		t.Fatalf("%+v %v %v", got, touched, err)
	}
	if _, touched, _ := f.s.UpdateGroup(g.ID, GroupPatch{Name: ptr("Studio")}); !reflect.DeepEqual(touched, []string{a.ID, b.ID}) {
		t.Fatal(touched)
	}
	if _, touched, _ := f.s.UpdateGroup(g.ID, GroupPatch{Members: ptr([]string{b.ID, c.ID})}); !reflect.DeepEqual(touched, []string{a.ID, b.ID, c.ID}) {
		t.Fatal(touched)
	}
	if _, touched, _ := f.s.UpdateGroup(g.ID, GroupPatch{Members: ptr([]string{b.ID, c.ID}), Name: ptr("Studio")}); touched != nil {
		t.Fatalf("an unchanged patch touched %v", touched)
	}
}

// A move takes the bot out of one group and into another, or into none, and says whose roster changed.
func TestMovingABotLeavesItInOneGroupAtMost(t *testing.T) {
	f := newStore(t)
	a, b, c := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"}), f.bot(t, Bot{Name: "C"})
	g := f.group(t, Group{Name: "House"}, a, b)
	h := f.group(t, Group{Name: "Side"}, c)

	if touched, err := f.s.MoveBot(a.ID, h.ID); err != nil || !reflect.DeepEqual(touched, []string{a.ID, b.ID, c.ID}) {
		t.Fatal(touched, err)
	}
	if in, _ := f.s.GroupsOf(a.ID); len(in) != 1 || in[0].ID != h.ID {
		t.Fatalf("%+v", in)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"B"}) {
		t.Fatal(names(ms))
	}
	if touched, err := f.s.MoveBot(a.ID, h.ID); err != nil || touched != nil {
		t.Fatal("a move to where it is", touched, err)
	}
	if touched, err := f.s.MoveBot(a.ID, ""); err != nil || !reflect.DeepEqual(touched, []string{c.ID, a.ID}) {
		t.Fatal(touched, err)
	}
	if in, _ := f.s.GroupsOf(a.ID); len(in) != 0 {
		t.Fatalf("%+v", in)
	}
	if _, err := f.s.MoveBot("bot_nope", g.ID); !errors.Is(err, ErrUnknownMember) {
		t.Fatal(err)
	}
	if _, err := f.s.MoveBot(b.ID, "grp_nope"); !errors.Is(err, ErrUnknown) {
		t.Fatal(err)
	}
	if in, _ := f.s.GroupsOf(b.ID); len(in) != 1 || in[0].ID != g.ID {
		t.Fatalf("a refused move moved: %+v", in)
	}
}

// A member list naming a bot of another group takes it from there, and tells the bots it left.
func TestAGroupUpdateMovesAMemberOutOfItsOtherGroup(t *testing.T) {
	f := newStore(t)
	a, b, c := f.bot(t, Bot{Name: "A"}), f.bot(t, Bot{Name: "B"}), f.bot(t, Bot{Name: "C"})
	g := f.group(t, Group{Name: "House"}, a, b)
	h := f.group(t, Group{Name: "Side"}, c)
	if _, touched, err := f.s.UpdateGroup(h.ID, GroupPatch{Members: ptr([]string{c.ID, a.ID})}); err != nil || !reflect.DeepEqual(touched, []string{c.ID, a.ID, b.ID}) {
		t.Fatal(touched, err)
	}
	if ms, _ := f.s.Members(g.ID); !reflect.DeepEqual(names(ms), []string{"B"}) {
		t.Fatal(names(ms))
	}
}
