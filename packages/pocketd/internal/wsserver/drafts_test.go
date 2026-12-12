package wsserver

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

// draftServer is an owner connection over a bot store holding one lead and the drafts it proposed.
func draftServer(t *testing.T, propose func(s *botstore.Store, lead botstore.Bot) []botstore.Draft) (*phone, *botstore.Store, []botstore.Draft) {
	t.Helper()
	var store *botstore.Store
	var drafts []botstore.Draft
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		store = botstore.Open(db, filepath.Join(t.TempDir(), "state"), os.RemoveAll)
		lead, err := store.CreateBot(botstore.Bot{Name: "Marketing lead"}, []byte("soul"), nil, 1)
		if err != nil {
			t.Fatal(err)
		}
		drafts = propose(store, lead)
		s.Bots = store
	})
	helloWith(p, proto.CapBotsV2)
	return p, store, drafts
}

// draftsUntil reads draft.list pushes until one shows draft id in status.
func draftsUntil(t *testing.T, p *phone, id, status string) map[string]any {
	t.Helper()
	for range 5 {
		for _, x := range p.recvType("draft.list")["drafts"].([]any) {
			if d := x.(map[string]any); d["id"] == id && d["status"] == status {
				return d
			}
		}
	}
	t.Fatalf("no draft.list showing %s %s", id, status)
	return nil
}

// ackAndDraft reads frames until it has seen the ack of request reqID and a draft.list showing draftID in status,
// in either order: the store's push and the reply race.
func ackAndDraft(t *testing.T, p *phone, reqID, draftID, status string) map[string]any {
	t.Helper()
	acked, shown := false, map[string]any(nil)
	for range 30 {
		m := p.recv()
		switch m["type"] {
		case "ack":
			acked = acked || m["id"] == reqID
		case "draft.list":
			for _, x := range m["drafts"].([]any) {
				if d := x.(map[string]any); d["id"] == draftID && d["status"] == status {
					shown = d
				}
			}
		}
		if acked && shown != nil {
			return shown
		}
	}
	t.Fatalf("no ack of %s with %s %s", reqID, draftID, status)
	return nil
}

// An owner gets the open drafts on hello, in W's shape; accepting one with edits makes the bot as edited, the draft
// shows accepted with the bot's id in its result, and a second accept is refused as gone.
func TestAnOwnerAcceptsADraftOnceAndSeesItAccepted(t *testing.T) {
	var lead botstore.Bot
	p, store, ds := draftServer(t, func(s *botstore.Store, l botstore.Bot) []botstore.Draft {
		lead = l
		d, err := s.ProposeBot(l.ID, botstore.BotDraft{Name: "SEO", Soul: "You audit the site."}, "Search needs an owner", time.Now().UnixMilli())
		if err != nil {
			t.Fatal(err)
		}
		return []botstore.Draft{d}
	})
	id := ds[0].ID
	d := draftsUntil(t, p, id, "open")
	if d["kind"] != "bot" || d["bot"].(map[string]any)["name"] != "SEO" || d["proposerBotId"] != lead.ID || d["why"] != "Search needs an owner" || d["result"] != nil {
		t.Fatalf("draft = %v", d)
	}

	p.send(fmt.Sprintf(`{"type":"draft.accept","id":"a1","draftId":%q,"edits":{"bot":{"name":"SEO watcher","soul":"You audit the site.","skills":[],"connectors":[]}}}`, id))
	made := ackAndDraft(t, p, "a1", id, "accepted")["result"].(map[string]any)["botIds"].([]any)
	b, err := store.Bot(made[0].(string))
	if err != nil || b.Name != "SEO watcher" || !b.FirstRun {
		t.Fatalf("bot = %+v, %v; want SEO watcher in first run", b, err)
	}

	p.send(fmt.Sprintf(`{"type":"draft.accept","id":"a2","draftId":%q}`, id))
	if m := p.recvType("error"); m["id"] != "a2" || m["code"] != proto.CodeDraftGone {
		t.Fatalf("second accept = %v, want %s", m, proto.CodeDraftGone)
	}
}

// Edits of another kind and a name already taken are refused and the draft stays open; accepted with a free name,
// the bot is made and named in the result. Dismissing a draft closes it and makes nothing.
func TestARefusedAcceptLeavesTheDraftOpenAndDismissCloses(t *testing.T) {
	p, store, ds := draftServer(t, func(s *botstore.Store, lead botstore.Bot) []botstore.Draft {
		now := time.Now().UnixMilli()
		g, err := s.ProposeBot(lead.ID, botstore.BotDraft{Name: "Marketing lead 2", Soul: "x"}, "why", now)
		if err != nil {
			t.Fatal(err)
		}
		b, err := s.ProposeBot(lead.ID, botstore.BotDraft{Name: "Social", Soul: "x"}, "why", now)
		if err != nil {
			t.Fatal(err)
		}
		return []botstore.Draft{g, b}
	})
	group, bot := ds[0].ID, ds[1].ID
	draftsUntil(t, p, group, "open")

	p.send(fmt.Sprintf(`{"type":"draft.accept","id":"r1","draftId":%q,"edits":{"skill":{"name":"x","body":"y"}}}`, group))
	if m := p.recvType("error"); m["id"] != "r1" {
		t.Fatalf("edits of another kind = %v, want an error", m)
	}
	draftsUntil(t, p, group, "open")

	if _, err := store.CreateBot(botstore.Bot{Name: "marketing LEAD 2"}, []byte("soul"), nil, 2); err != nil {
		t.Fatal(err)
	}
	p.send(fmt.Sprintf(`{"type":"draft.accept","id":"r2","draftId":%q}`, group))
	if m := p.recvType("error"); m["id"] != "r2" || m["code"] != proto.CodeBotExists {
		t.Fatalf("taken name = %v, want %s", m, proto.CodeBotExists)
	}
	draftsUntil(t, p, group, "open")

	p.send(fmt.Sprintf(`{"type":"draft.accept","id":"r3","draftId":%q,"edits":{"bot":{"name":"SEO","soul":"x","skills":[],"connectors":[]}}}`, group))
	res := ackAndDraft(t, p, "r3", group, "accepted")["result"].(map[string]any)
	made, err := store.BotByName("SEO")
	if ids, _ := res["botIds"].([]any); err != nil || len(ids) != 1 || ids[0] != made.ID {
		t.Fatalf("result = %v, bot = %+v, %v; want the new SEO bot", res, made, err)
	}

	p.send(fmt.Sprintf(`{"type":"draft.dismiss","id":"d1","draftId":%q}`, bot))
	ackAndDraft(t, p, "d1", bot, "dismissed")
	if _, err := store.BotByName("Social"); err == nil {
		t.Fatal("a dismissed draft made its bot")
	}
}
