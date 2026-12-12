package mcp

import (
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/orch"
)

// A bot's propose_bot writes one open draft with its reason and returns its id and status only; no bot is made.
func TestABotProposesABotAsADraftAndNoBotIsMade(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	asBot(f, pm)
	sc := f.ok(t, "propose_bot", `{"name":"SEO","soul":"You audit the site.","why":"Search needs an owner","skills":[{"name":"audit-checklist","body":"# Audit"}],"connectors":["Search Console"]}`)
	id, _ := sc["draftId"].(string)
	if !strings.HasPrefix(id, "drf_") || sc["status"] != "open" || sc["expiresAt"] == nil {
		t.Fatalf("reply = %v", sc)
	}
	if _, has := sc["soul"]; has {
		t.Fatalf("reply %v hands the draft's body back", sc)
	}
	ds, _ := store.Drafts(0)
	if len(ds) != 1 || ds[0].ID != id || ds[0].Proposer != pm.ID || ds[0].Kind != botstore.DraftBot || ds[0].Why != "Search needs an owner" {
		t.Fatalf("drafts = %+v", ds)
	}
	if b, _ := ds[0].Bot(); b.Name != "SEO" || b.Skills[0].Name != "audit-checklist" || b.Connectors[0] != "Search Console" {
		t.Fatalf("body = %+v", b)
	}
	if bs, _ := store.Bots(); len(bs) != 1 {
		t.Fatalf("bots = %d, want only PM", len(bs))
	}
}

// A session that is no bot can't propose, and a draft with no reason, or no bot could be made from, is refused as invalid.
func TestOnlyABotProposesAndABadDraftIsRefused(t *testing.T) {
	f := newFixture(t)
	store, pm := botStoreFixture(t, f)
	if sc, isErr := f.call(t, "propose_bot", `{"name":"SEO","soul":"x","why":"y"}`); !isErr || errorCode(sc) != orch.CodeForbidden {
		t.Fatalf("from a plain session = %v, want %s", sc, orch.CodeForbidden)
	}
	asBot(f, pm)
	for _, args := range []string{
		`{"name":"SEO","soul":"x"}`,
		`{"name":"SEO","soul":"x","why":"y","skills":[{"name":"../escape","body":"x"}]}`,
		`{"name":"","soul":"x","why":"y"}`,
	} {
		if sc, isErr := f.call(t, "propose_bot", args); !isErr || errorCode(sc) != orch.CodeInvalid {
			t.Fatalf("%s = %v, want %s", args, sc, orch.CodeInvalid)
		}
	}
	if ds, _ := store.Drafts(0); len(ds) != 0 {
		t.Fatalf("drafts = %+v, want none", ds)
	}
}

// A bot proposes bots and skills, never a group: groups are the owner's to make (decision 5).
func TestABotProposesNoGroup(t *testing.T) {
	for _, list := range botToolLists {
		for _, tool := range list() {
			if strings.Contains(tool.Name, "group") {
				t.Errorf("bots still have %s", tool.Name)
			}
		}
	}
}
