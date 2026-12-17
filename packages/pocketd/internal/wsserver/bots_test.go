package wsserver

import (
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

// An owner that offers bots.v2 gets every bot and group on hello, each project as its path, and the bots again after a change.
func TestAnOwnerSpeakingBotsV2GetsBotsAndGroupsOnHelloAndAgainAfterAChange(t *testing.T) {
	project := t.TempDir()
	var store *botstore.Store
	var lead, scout botstore.Bot
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(project, nil); err != nil {
			t.Fatal(err)
		}
		id := reg.Load().Repos[project].ID
		store = botstore.Open(db, filepath.Join(t.TempDir(), "state"), os.RemoveAll)
		if lead, err = store.CreateBot(botstore.Bot{Name: "Tech Lead", Project: id, Access: "full", Paused: true}, []byte("soul"), nil, 1); err != nil {
			t.Fatal(err)
		}
		if scout, err = store.CreateBot(botstore.Bot{Name: "Scout", Access: "ask"}, []byte("soul"), nil, 2); err != nil {
			t.Fatal(err)
		}
		if _, err := store.CreateGroup(botstore.Group{Name: "Crew", Project: id, GitHubIdentity: botstore.IdentityApp, Folder: "groups/crew"}, []string{lead.ID, scout.ID}, 3); err != nil {
			t.Fatal(err)
		}
		s.Bots, s.Registry = store, reg
	})
	helloWith(p, proto.CapBotsV2)

	bots := p.recvType("bot.list")["bots"].([]any)
	if len(bots) != 2 {
		t.Fatalf("bots = %v, want Tech Lead and Scout", bots)
	}
	tl, sc := bots[0].(map[string]any), bots[1].(map[string]any)
	if tl["id"] != lead.ID || tl["name"] != "Tech Lead" || tl["project"] != project || tl["access"] != "full" || tl["paused"] != true {
		t.Fatalf("lead = %v", tl)
	}
	if _, has := sc["project"]; has || sc["id"] != scout.ID {
		t.Fatalf("a bot of no project = %v", sc)
	}

	groups := p.recvType("group.list")["groups"].([]any)
	if len(groups) != 1 {
		t.Fatalf("groups = %v", groups)
	}
	g := groups[0].(map[string]any)
	if g["name"] != "Crew" || g["leadBotId"] != nil || g["project"] != project || g["githubIdentity"] != "app" ||
		fmt.Sprint(g["members"]) != fmt.Sprint([]any{lead.ID, scout.ID}) {
		t.Fatalf("group = %v", g)
	}

	if _, err := store.CreateBot(botstore.Bot{Name: "Designer", Access: "ask"}, []byte("soul"), nil, 4); err != nil {
		t.Fatal(err)
	}
	if again := p.recvType("bot.list")["bots"].([]any); len(again) != 3 {
		t.Fatalf("after a bot is made, bots = %v, want 3", again)
	}
}

func TestASecondHelloOnTheSameSocketGetsTheBotsAndGroupsAgain(t *testing.T) {
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		store := botstore.Open(db, filepath.Join(t.TempDir(), "state"), os.RemoveAll)
		if _, err := store.CreateBot(botstore.Bot{Name: "Scout", Access: "ask"}, []byte("soul"), nil, 1); err != nil {
			t.Fatal(err)
		}
		s.Bots = store
	})
	helloWith(p, proto.CapBotsV2)
	p.recvType("bot.list")
	p.recvType("group.list")
	helloWith(p, proto.CapBotsV2)
	if bots := p.recvType("bot.list")["bots"].([]any); len(bots) != 1 {
		t.Fatalf("bots = %v", bots)
	}
	p.recvType("group.list")
}

// A bot's project id goes out as the project's path, its home chat as terminalId, and an id no longer listed as no project.
func TestABotsProjectIsSentAsItsPathAndItsConnectorsByName(t *testing.T) {
	paths := projectPaths(registry.File{Projects: []string{"/w/app"}, Repos: map[string]registry.Repo{"/w/app": {ID: "p1"}}})
	got := botInfos([]botstore.Bot{
		{ID: "b1", Name: "PM", Project: "p1", Access: "ask", Terminal: "t1", CreatedAt: 1},
		{ID: "b2", Name: "Old", Project: "p9", Access: "ask", CreatedAt: 2},
	}, paths, nil)
	if got[0].Project != "/w/app" || got[0].TerminalID != "t1" || got[0].CreatedAt != 1 {
		t.Fatalf("bot in a listed project = %+v", got[0])
	}
	if got[1].Project != "" {
		t.Fatalf("bot in a project no longer listed = %+v, want no project", got[1])
	}
	named := botInfos([]botstore.Bot{{ID: "b1", Name: "PM", Access: "ask"}}, paths, map[string][]string{"b1": {"linear", "files"}})
	if !reflect.DeepEqual(named[0].Connectors, []string{"linear", "files"}) || got[0].Connectors != nil {
		t.Fatalf("connectors = %v and %v", named[0].Connectors, got[0].Connectors)
	}
	groups := groupInfos([]botstore.Group{{ID: "g1", Name: "Crew", Project: "p1"}}, map[string][]string{"g1": {"b1"}}, paths)
	if groups[0].Project != "/w/app" || len(groups[0].Members) != 1 {
		t.Fatalf("group = %+v", groups[0])
	}
}

// A bot goes out with its avatar and whether it still has its first-run setup ahead.
func TestABotsAvatarAndFirstRunAreSent(t *testing.T) {
	got := botInfos([]botstore.Bot{
		{ID: "b1", Name: "SEO watcher", Access: "ask", Avatar: "🔎", FirstRun: true, CreatedAt: 1},
		{ID: "b2", Name: "PM", Access: "ask", CreatedAt: 2},
	}, nil, nil)
	if got[0].Avatar != "🔎" || !got[0].FirstRun {
		t.Fatalf("new bot = %+v", got[0])
	}
	if got[1].Avatar != "" || got[1].FirstRun {
		t.Fatalf("set-up bot = %+v", got[1])
	}
}
