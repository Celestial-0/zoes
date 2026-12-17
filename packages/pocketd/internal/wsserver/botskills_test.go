package wsserver

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

// skillsPhone is an owner speaking bots.v2 to a pocketd whose bot Scout holds the skill deploy, put in its folder
// by hand and not approved.
func skillsPhone(t *testing.T) (*phone, *botstore.Store, botstore.Bot, string) {
	t.Helper()
	var store *botstore.Store
	var scout botstore.Bot
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		state := filepath.Join(t.TempDir(), "state")
		store = botstore.Open(db, state, os.RemoveAll)
		var err error
		if scout, err = store.CreateBot(botstore.Bot{Name: "Scout"}, []byte("soul"), nil, 1); err != nil {
			t.Fatal(err)
		}
		dir := filepath.Join(botstore.SkillsDir(state, scout.ID), "deploy")
		if err := os.MkdirAll(dir, 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "SKILL.md"), []byte("Run make deploy."), 0o600); err != nil {
			t.Fatal(err)
		}
		s.Bots = store
	})
	helloWith(p, proto.CapBotsV2)
	return p, store, scout, botstore.SkillSHA([]byte("Run make deploy."))
}

func TestAnOwnerGetsEachBotsSkillsWithTheBotList(t *testing.T) {
	p, _, scout, sha := skillsPhone(t)
	m := p.recvType("bot.skills")
	skills, _ := m["skills"].([]any)
	if m["botId"] != scout.ID || len(skills) != 1 {
		t.Fatalf("bot.skills = %v", m)
	}
	if s := skills[0].(map[string]any); s["name"] != "deploy" || s["sha"] != sha || s["approved"] != false {
		t.Fatalf("skill = %v", s)
	}
}

func TestTheOwnerApprovesASkillAsShownAndRejectsIt(t *testing.T) {
	p, store, scout, sha := skillsPhone(t)
	p.recvType("bot.skills")

	p.send(fmt.Sprintf(`{"type":"bot.skill.approve","id":"a1","botId":%q,"name":"deploy","sha":%q}`, scout.ID, sha))
	if m := p.reply("a1"); m["type"] != "ack" {
		t.Fatalf("approve = %v", m)
	}
	if skills, _ := store.Skills(scout.ID); len(skills) != 1 || !skills[0].Approved {
		t.Fatalf("skills after approve = %v", skills)
	}

	p.send(fmt.Sprintf(`{"type":"bot.skill.reject","id":"r1","botId":%q,"name":"deploy"}`, scout.ID))
	if m := p.reply("r1"); m["type"] != "ack" {
		t.Fatalf("reject = %v", m)
	}
	if skills, _ := store.Skills(scout.ID); len(skills) != 0 {
		t.Fatalf("skills after reject = %v", skills)
	}
}

func TestAnApprovalOfTextTheOwnerDidNotSeeIsRefusedWithTheSkillsAsTheyStand(t *testing.T) {
	p, store, scout, sha := skillsPhone(t)
	p.recvType("bot.skills")

	p.send(fmt.Sprintf(`{"type":"bot.skill.approve","id":"a1","botId":%q,"name":"deploy","sha":"0000"}`, scout.ID))
	if m := p.reply("a1"); m["type"] != "error" || m["code"] != proto.CodeStaleFile {
		t.Fatalf("stale approve = %v", m)
	}
	if m := p.recvType("bot.skills"); m["skills"].([]any)[0].(map[string]any)["sha"] != sha {
		t.Fatalf("the skills sent back = %v", m)
	}
	if skills, _ := store.Skills(scout.ID); skills[0].Approved {
		t.Fatal("approved anyway")
	}

	for id, raw := range map[string]string{
		"u1": `{"type":"bot.skill.approve","id":"u1","botId":"bot_nobody","name":"deploy","sha":"0000"}`,
		"u2": fmt.Sprintf(`{"type":"bot.skill.reject","id":"u2","botId":%q,"name":"missing"}`, scout.ID),
	} {
		p.send(raw)
		if m := p.reply(id); m["type"] != "error" || m["code"] != proto.CodeUnknownBot {
			t.Fatalf("%s = %v", id, m)
		}
	}
}
