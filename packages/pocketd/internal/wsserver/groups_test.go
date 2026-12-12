package wsserver

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

type groupRig struct {
	p            *phone
	store        *botstore.Store
	project      string // a listed project's path
	id           string // its project id
	ana, ben, cy botstore.Bot
}

// groupServer is an owner conn that offers bots.v2, over a store holding bots Ana, Ben and Cy and one listed project.
func groupServer(t *testing.T) *groupRig {
	t.Helper()
	r := &groupRig{project: t.TempDir()}
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(r.project, nil); err != nil {
			t.Fatal(err)
		}
		r.id = reg.Load().Repos[r.project].ID
		r.store = botstore.Open(db, filepath.Join(t.TempDir(), "state"), os.RemoveAll)
		made := map[string]*botstore.Bot{"Ana": &r.ana, "Ben": &r.ben, "Cy": &r.cy}
		for _, name := range []string{"Ana", "Ben", "Cy"} {
			if *made[name], err = r.store.CreateBot(botstore.Bot{Name: name, Access: "ask"}, []byte("soul"), nil, 1); err != nil {
				t.Fatal(err)
			}
		}
		s.Bots, s.Registry = r.store, reg
	})
	r.p = p
	helloWith(p, proto.CapBotsV2)
	p.recvType("group.list")
	return r
}

// reply is the ack or error answering request id, skipping the pushes around it.
func (r *groupRig) reply(id string) map[string]any {
	r.p.t.Helper()
	for range 20 {
		if m := r.p.recv(); m["id"] == id && (m["type"] == "ack" || m["type"] == "error") {
			return m
		}
	}
	r.p.t.Fatalf("no reply to %s", id)
	return nil
}

func (r *groupRig) memberNames(t *testing.T, group string) []string {
	t.Helper()
	ms, err := r.store.Members(group)
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	for _, b := range ms {
		out = append(out, b.Name)
	}
	return out
}

// An owner makes a group of chosen bots in a listed project, and every client hears of it.
func TestAnOwnerCreatesAGroupWithMembersAndAProject(t *testing.T) {
	r := groupServer(t)
	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"g1","name":"Crew","project":%q,"members":[%q,%q],"githubIdentity":"app"}`,
		r.project, r.ana.ID, r.ben.ID))
	if m := r.reply("g1"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	gs, err := r.store.Groups()
	if err != nil || len(gs) != 1 {
		t.Fatalf("%+v %v", gs, err)
	}
	if g := gs[0]; g.Name != "Crew" || g.Project != r.id || g.GitHubIdentity != botstore.IdentityApp {
		t.Fatalf("%+v", g)
	}
	if got := r.memberNames(t, gs[0].ID); !reflect.DeepEqual(got, []string{"Ana", "Ben"}) {
		t.Fatal(got)
	}
	// The feed's group.list push (bots_test.go) may land before or after the ack, so it isn't asserted here.
}

// A create naming a bot or a project that isn't there is refused by code, and none makes a group.
func TestAGroupCreateNamingAnUnknownBotOrProjectIsRefusedByCode(t *testing.T) {
	r := groupServer(t)
	for id, c := range map[string]struct{ raw, code string }{
		"u1": {fmt.Sprintf(`{"type":"group.create","id":"u1","name":"Crew","members":[%q,"bot_nope"],"githubIdentity":"app"}`, r.ana.ID), proto.CodeUnknownBot},
		"u2": {fmt.Sprintf(`{"type":"group.create","id":"u2","name":"Crew","project":"/no/such/project","members":[%q],"githubIdentity":"app"}`, r.ana.ID), proto.CodeUnknownProject},
	} {
		r.p.send(c.raw)
		if m := r.reply(id); m["type"] != "error" || m["code"] != c.code {
			t.Fatalf("%s: %v", id, m)
		}
		r.p.recvType("group.list") // the refused change is taken back
	}
	if gs, _ := r.store.Groups(); len(gs) != 0 {
		t.Fatalf("%+v", gs)
	}
}

// An owner renames a group and replaces its members in one update, then deletes it; a group that
// isn't there is refused by code.
func TestAnOwnerChangesAndDeletesAGroup(t *testing.T) {
	r := groupServer(t)
	g, err := r.store.CreateGroup(botstore.Group{Name: "Crew"}, []string{r.ana.ID, r.ben.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"c1","groupId":%q,"patch":{"name":"Studio","members":[%q,%q]}}`,
		g.ID, r.cy.ID, r.ben.ID))
	if m := r.reply("c1"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if got, _ := r.store.Group(g.ID); got.Name != "Studio" {
		t.Fatalf("%+v", got)
	}
	if got := r.memberNames(t, g.ID); !reflect.DeepEqual(got, []string{"Cy", "Ben"}) {
		t.Fatal(got)
	}

	r.p.send(`{"type":"group.update","id":"c2","groupId":"grp_nope","patch":{"name":"X"}}`)
	if m := r.reply("c2"); m["code"] != proto.CodeUnknownGroup {
		t.Fatalf("%v", m)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"c3","groupId":%q,"patch":{"members":[%q,"bot_nope"]}}`, g.ID, r.ana.ID))
	if m := r.reply("c3"); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("%v", m)
	}

	r.p.send(fmt.Sprintf(`{"type":"group.delete","id":"d1","groupId":%q}`, g.ID))
	if m := r.reply("d1"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if _, err := r.store.Group(g.ID); !errors.Is(err, botstore.ErrUnknown) {
		t.Fatal(err)
	}
	if bs, _ := r.store.Bots(); len(bs) != 3 {
		t.Fatalf("deleting a hand-made group took its bots: %d left", len(bs))
	}
	r.p.send(fmt.Sprintf(`{"type":"group.delete","id":"d2","groupId":%q}`, g.ID))
	if m := r.reply("d2"); m["code"] != proto.CodeUnknownGroup {
		t.Fatalf("%v", m)
	}
}

// Without bots.v2 the group verbs are as unknown as they were before it.
func TestGroupVerbsWithoutBotsV2AreMalformed(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		s.Bots = botstore.Open(dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db")), t.TempDir(), os.RemoveAll)
	})
	helloWith(p)
	p.send(`{"type":"group.delete","id":"x","groupId":"grp_a"}`)
	if m := p.recv(); m["type"] != "error" || m["message"] != "Malformed message" {
		t.Fatalf("%v", m)
	}
}

// Own login is refused by code until the client acknowledges the warning; keeping it, or going back to the App,
// needs no acknowledgement.
func TestOwnLoginOnAGroupNeedsTheWarningAcknowledged(t *testing.T) {
	r := groupServer(t)
	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"o1","name":"Mine","members":[%q],"githubIdentity":"owner"}`, r.ana.ID))
	if m := r.reply("o1"); m["code"] != proto.CodeOwnLoginNotAcknowledged {
		t.Fatalf("%v", m)
	}
	if gs, _ := r.store.Groups(); len(gs) != 0 {
		t.Fatalf("made %+v", gs)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.create","id":"o2","name":"Mine","members":[%q],"githubIdentity":"owner","ackOwnLogin":true}`, r.ana.ID))
	if m := r.reply("o2"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	gs, _ := r.store.Groups()
	if len(gs) != 1 || gs[0].GitHubIdentity != botstore.IdentityOwner {
		t.Fatalf("%+v", gs)
	}
	mine := gs[0].ID

	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"o3","groupId":%q,"patch":{"name":"Still mine"}}`, mine))
	if m := r.reply("o3"); m["type"] != "ack" {
		t.Fatalf("a rename of an own-login group asked again: %v", m)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"o4","groupId":%q,"patch":{"githubIdentity":"app"}}`, mine))
	if m := r.reply("o4"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"o5","groupId":%q,"patch":{"githubIdentity":"owner"}}`, mine))
	if m := r.reply("o5"); m["code"] != proto.CodeOwnLoginNotAcknowledged {
		t.Fatalf("%v", m)
	}
	if g, _ := r.store.Group(mine); g.GitHubIdentity != botstore.IdentityApp {
		t.Fatalf("an unacknowledged switch changed it: %+v", g)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.update","id":"o6","groupId":%q,"patch":{"githubIdentity":"owner"},"ackOwnLogin":true}`, mine))
	if m := r.reply("o6"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if g, _ := r.store.Group(mine); g.GitHubIdentity != botstore.IdentityOwner {
		t.Fatalf("%+v", g)
	}
}

// A group has no lead to open, so group.open is no verb any more: it is refused and opens nothing.
func TestGroupOpenIsRefusedAndOpensNothing(t *testing.T) {
	r := groupServer(t)
	g, err := r.store.CreateGroup(botstore.Group{Name: "Open"}, []string{r.ana.ID, r.ben.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.open","id":"p1","groupId":%q}`, g.ID))
	if m := r.reply("p1"); m["type"] != "error" {
		t.Fatalf("%v", m)
	}
	if bs, _ := r.store.Bots(); bs[0].Terminal != "" || bs[1].Terminal != "" {
		t.Fatalf("a chat was opened: %+v", bs)
	}
}

// group.move takes a bot into a group or out of any in one step, never deleting the group it names.
func TestAnOwnerMovesABotBetweenFolders(t *testing.T) {
	r := groupServer(t)
	g, err := r.store.CreateGroup(botstore.Group{Name: "Crew"}, []string{r.ana.ID, r.ben.ID}, 1)
	if err != nil {
		t.Fatal(err)
	}
	h, err := r.store.CreateGroup(botstore.Group{Name: "Side"}, []string{r.cy.ID}, 2)
	if err != nil {
		t.Fatal(err)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.move","id":"m1","botId":%q,"groupId":%q}`, r.ana.ID, h.ID))
	if m := r.reply("m1"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if got := r.memberNames(t, h.ID); !reflect.DeepEqual(got, []string{"Cy", "Ana"}) {
		t.Fatal(got)
	}
	if got := r.memberNames(t, g.ID); !reflect.DeepEqual(got, []string{"Ben"}) {
		t.Fatal(got)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.move","id":"m2","botId":%q}`, r.ana.ID))
	if m := r.reply("m2"); m["type"] != "ack" {
		t.Fatalf("%v", m)
	}
	if got := r.memberNames(t, h.ID); !reflect.DeepEqual(got, []string{"Cy"}) {
		t.Fatal(got)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.move","id":"m3","botId":"bot_nope","groupId":%q}`, g.ID))
	if m := r.reply("m3"); m["code"] != proto.CodeUnknownBot {
		t.Fatalf("%v", m)
	}
	r.p.send(fmt.Sprintf(`{"type":"group.move","id":"m4","botId":%q,"groupId":"grp_nope"}`, r.ana.ID))
	if m := r.reply("m4"); m["code"] != proto.CodeUnknownGroup {
		t.Fatalf("%v", m)
	}
}
