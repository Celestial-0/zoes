package proto

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func TestDesignAgentServerGoldensAreTheWire(t *testing.T) {
	for name, msg := range map[string]any{
		"design_review":        NewDesignReview("r1", "a1", kyoto, 8, []DesignViewport{{"desktop", 1280, 860}, {"phone", 390, 844}}, []string{"#hero", ".cta"}, 1797651030000),
		"design_review_cancel": NewDesignReviewCancel("r1"),
		"design_activity":      NewDesignActivity("h1", kyoto, 8, "a1", "op1", 2, DesignPhaseEdit, "#hero h1"),
		"design_activity_done": NewDesignActivity("h1", kyoto, 9, "a1", "op1", 4, DesignPhaseDone, ""),
		"design_bind_ack":      Ack{Type: "ack", ID: "b1", DesignID: kyoto, ContentRev: 8},
	} {
		got, err := json.Marshal(msg)
		if err != nil {
			t.Fatal(err)
		}
		want, err := os.ReadFile(filepath.Join("testdata", "golden", "server", name+".json"))
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(bytes.TrimSpace(want), got) {
			t.Errorf("%s:\n got %s\nwant %s", name, got, want)
		}
	}
}

func TestEveryDesignAgentVerbHasAClientGoldenThatDecodes(t *testing.T) {
	want := map[string][]string{
		"design.bind":         {"design_bind"},
		"design.reviewResult": {"design_review_result", "design_review_result_unavailable", "design_review_result_stale"},
	}
	verbs := DesignAgentVerbs()
	if len(verbs) != len(want) {
		t.Fatalf("verbs %v", verbs)
	}
	for verb, files := range want {
		if !slices.Contains(verbs, verb) {
			t.Errorf("%s is not in DesignAgentVerbs", verb)
		}
		for _, file := range files {
			m, err := DecodeClient(golden(t, "client", file+".json"))
			if err != nil || m.Type != verb {
				t.Errorf("%s: %v (type %q)", file, err, m.Type)
			}
		}
	}
}

func TestDesignAgentClientGoldensDecodeToTheirFields(t *testing.T) {
	bind, _ := DecodeClient(golden(t, "client", "design_bind.json"))
	ok, _ := DecodeClient(golden(t, "client", "design_review_result.json"))
	gone, _ := DecodeClient(golden(t, "client", "design_review_result_unavailable.json"))
	stale, _ := DecodeClient(golden(t, "client", "design_review_result_stale.json"))
	switch {
	case bind.DesignID != kyoto || bind.AgentID != "a1":
		t.Errorf("bind %+v", bind)
	case ok.ReviewResult == nil || ok.ReviewResult.Status != "ok" || ok.ReviewResult.ContentRev != 8 || len(ok.ReviewResult.Captures) != 2:
		t.Errorf("ok %+v", ok.ReviewResult)
	case ok.ReviewResult.Captures[0].Targets[0].Box == nil || ok.ReviewResult.Captures[0].Targets[1].Box != nil || ok.ReviewResult.Captures[0].Targets[0].Box.Height != 320:
		t.Errorf("targets %+v", ok.ReviewResult.Captures[0].Targets)
	case gone.ReviewResult == nil || gone.ReviewResult.Status != "unavailable" || gone.ReviewResult.Reason == "" || len(gone.ReviewResult.Captures) != 0:
		t.Errorf("unavailable %+v", gone.ReviewResult)
	case stale.ReviewResult == nil || stale.ReviewResult.Status != "stale" || stale.ReviewResult.ContentRev != 9:
		t.Errorf("stale %+v", stale.ReviewResult)
	}
}

func TestDesignAgentMessagesWithTheWrongShapeAreMalformed(t *testing.T) {
	cap := `{"viewport":{"name":"desktop","width":1280,"height":860},"path":"/a.png","pixelWidth":1280,"pixelHeight":860}`
	head := `{"type":"design.reviewResult","id":"r","designId":"` + kyoto + `","contentRev":8,`
	for _, bad := range []string{
		`{"type":"design.bind","id":"b","designId":"` + kyoto + `"}`,
		`{"type":"design.bind","id":"b","agentId":"a1"}`,
		`{"type":"design.bind","id":"b","designId":null,"agentId":"a1"}`,
		`{"type":"design.reviewResult","id":"r","status":"ok","contentRev":8}`,
		head + `"status":"maybe"}`,
		head + `"status":"ok"}`,
		head + `"status":"ok","captures":[]}`,
		head + `"status":"ok","captures":[` + strings.Repeat(cap+",", 4) + cap + `]}`,
		head + `"status":"ok","captures":[{"viewport":{"name":"desktop","width":0,"height":860},"path":"/a.png","pixelWidth":1,"pixelHeight":1}]}`,
		head + `"status":"ok","captures":[{"viewport":{"name":"desktop","width":1280,"height":860},"path":"","pixelWidth":1,"pixelHeight":1}]}`,
		head + `"status":"unavailable"}`,
		head + `"status":"unavailable","reason":"` + strings.Repeat("x", 201) + `"}`,
		head + `"status":"stale","captures":[` + cap + `]}`,
		`{"type":"design.reviewResult","id":"r","status":"stale","designId":"` + kyoto + `","contentRev":-1}`,
	} {
		if _, err := DecodeClient([]byte(bad)); err == nil {
			t.Errorf("accepted %s", bad)
		}
	}
}

func TestDesignAgentIsServedAlongsideDesign(t *testing.T) {
	if !slices.Contains(ServerCaps, CapDesignAgent) || CapDesignAgent != "design-agent.v1" {
		t.Fatalf("cap %q in %v", CapDesignAgent, ServerCaps)
	}
}
