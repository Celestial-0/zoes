package mcp

import (
	"encoding/json"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/statedb/dbtest"
)

// skillBot makes the fixture's caller bot Scout's chat run, on a real bot store; it returns the store, the bot
// and the state folder.
func skillBot(t *testing.T, f *fixture) (*botstore.Store, botstore.Bot, string) {
	t.Helper()
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	state := filepath.Join(t.TempDir(), "state")
	store := botstore.Open(db, state, os.RemoveAll)
	b, err := store.CreateBot(botstore.Bot{Name: "Scout"}, []byte("soul"), nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	f.host.bots = store
	botCaller(f, orch.Hop{Caller: &botstore.Run{ID: "run_scout", BotID: b.ID, Kind: botstore.KindChat, Chain: []string{b.ID}}})
	return store, b, state
}

func TestAProposedSkillIsADraftNoRunCanRead(t *testing.T) {
	f := newFixture(t)
	store, b, state := skillBot(t, f)
	const body = "Check every page title first."
	sc := f.ok(t, "propose_skill", `{"name":"seo-audit","body":"`+body+`","why":"You said: do it this way next time"}`)
	id, _ := sc["draftId"].(string)
	if id == "" {
		t.Fatalf("result %v", sc)
	}
	if raw, _ := json.Marshal(sc); strings.Contains(string(raw), body) {
		t.Fatalf("the result hands the body back: %s", raw)
	}
	// Nothing under the bot's folder holds it: Read and Grep of the folder find nothing.
	filepath.WalkDir(botstore.BotDir(state, b.ID), func(path string, d fs.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			if got, _ := os.ReadFile(path); strings.Contains(string(got), body) {
				t.Errorf("%s holds the draft", path)
			}
		}
		return nil
	})
	if skills, err := store.Skills(b.ID); err != nil || len(skills) != 0 {
		t.Fatalf("skills = %v, %v", skills, err)
	}
	drafts, err := store.Drafts(time.Now().UnixMilli())
	if err != nil || len(drafts) != 1 {
		t.Fatalf("drafts = %v, %v", drafts, err)
	}
	var d botstore.SkillDraft
	json.Unmarshal(drafts[0].Body, &d)
	if drafts[0].ID != id || drafts[0].Kind != botstore.DraftSkill || drafts[0].Proposer != b.ID || d.Name != "seo-audit" || d.Body != body {
		t.Fatalf("draft = %+v, body %+v", drafts[0], d)
	}
}

func TestOnlyABotProposesASkill(t *testing.T) {
	f := newFixture(t)
	sc, isErr := f.call(t, "propose_skill", `{"name":"seo-audit","body":"x","why":"y"}`)
	if !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("a plain session's proposal = %v", sc)
	}
}

func TestASkillWithABadNameOrNoBodyIsRefusedAndNoDraftIsMade(t *testing.T) {
	f := newFixture(t)
	store, _, _ := skillBot(t, f)
	for _, args := range []string{`{"name":"../soul","body":"x","why":"y"}`, `{"name":"seo","body":"  ","why":"y"}`} {
		if sc, isErr := f.call(t, "propose_skill", args); !isErr || errorCode(sc) != orch.CodeInvalid {
			t.Errorf("%s = %v", args, sc)
		}
	}
	if drafts, _ := store.Drafts(time.Now().UnixMilli()); len(drafts) != 0 {
		t.Fatalf("drafts = %v", drafts)
	}
}
