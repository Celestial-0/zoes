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

const (
	kyoto    = "0194b3a0-0000-7000-8000-000000000001"
	orbit    = "0194b3a0-0000-7000-8000-000000000002"
	folderF1 = "0194b3a0-0000-7000-8000-0000000000f1"
)

// The design goldens are the compact lines the plan freezes, so they are compared as marshalled, not indented.
func TestDesignServerGoldenIsTheFrozenWire(t *testing.T) {
	p, f := "p-zoes", folderF1
	for name, msg := range map[string]any{
		"design_list": DesignList{Type: "design.list", ID: "d1", CatalogVersion: 21,
			Folders: []DesignFolder{{ID: folderF1, Name: "Editorial", CreatedAt: 1797650000000}},
			Designs: []DesignSummary{
				{ID: kyoto, ProjectID: &p, FolderID: &f, Title: "Kyoto travel guide", ContentRev: 8, OriginHostID: "h1", CreatedAt: 1797640000000, UpdatedAt: 1797651000000},
				{ID: orbit, Title: "Orbit", ContentRev: 1, OriginHostID: "h1", CreatedAt: 1797640000000, UpdatedAt: 1797640000000},
			}, NextCursor: "c2"},
		"design_get": DesignGet{Type: "design.get", ID: "d2", Document: []byte("<h1>Kyoto</h1>"),
			Design: DesignSummary{ID: kyoto, ProjectID: &p, Title: "Kyoto travel guide", ContentRev: 8, OriginHostID: "h1", CreatedAt: 1797640000000, UpdatedAt: 1797651000000}},
		"design_ack":     Ack{Type: "ack", ID: "d5", FolderID: folderF1, CatalogVersion: 22},
		"design_changed": NewDesignChanged(22, kyoto, 8),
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

func TestEveryDesignVerbHasAClientGoldenThatDecodes(t *testing.T) {
	want := map[string]string{
		"design.list": "design_list", "design.get": "design_get", "design.import": "design_import", "design.save": "design_save",
		"design.folder.create": "design_folder_create", "design.folder.rename": "design_folder_rename", "design.folder.delete": "design_folder_delete", "design.move": "design_move",
	}
	verbs := DesignVerbs()
	if len(verbs) != len(want) {
		t.Fatalf("verbs %v", verbs)
	}
	for verb, file := range want {
		m, err := DecodeClient(golden(t, "client", file+".json"))
		if err != nil || m.Type != verb {
			t.Errorf("%s: %v (type %q)", file, err, m.Type)
		}
		if !slices.Contains(verbs, verb) {
			t.Errorf("%s is not in DesignVerbs", verb)
		}
	}
}

func TestDesignClientGoldensDecodeToTheirFields(t *testing.T) {
	list, _ := DecodeClient(golden(t, "client", "design_list.json"))
	save, _ := DecodeClient(golden(t, "client", "design_save.json"))
	create, _ := DecodeClient(golden(t, "client", "design_folder_create.json"))
	move, _ := DecodeClient(golden(t, "client", "design_move.json"))
	imp, _ := DecodeClient(golden(t, "client", "design_import.json"))
	switch {
	case list.DesignCursor != "c2":
		t.Errorf("cursor %q", list.DesignCursor)
	case save.DesignID != kyoto || save.ExpectedContentRev != 7 || string(save.Document) != "<h1>Kyoto</h1>":
		t.Errorf("save %+v", save)
	case create.CreateID != folderF1 || create.Name != "Summer" || create.ExpectedCatalogVersion != 21 || !slices.Equal(create.DesignIDs, []string{kyoto}):
		t.Errorf("create %+v", create)
	case move.MoveFolderID != nil || move.ExpectedCatalogVersion != 24 || len(move.DesignIDs) != 2:
		t.Errorf("move %+v", move)
	case imp.AgentID != "a1" || imp.CallID != "call_7":
		t.Errorf("import %+v", imp)
	}
}

func TestMovingNeedsAFolderIdThatIsAStringOrAnExplicitNull(t *testing.T) {
	ids := `"designIds":["` + kyoto + `"],"expectedCatalogVersion":1`
	m, err := DecodeClient([]byte(`{"type":"design.move","id":"m",` + ids + `,"folderId":"` + folderF1 + `"}`))
	if err != nil || m.MoveFolderID == nil || *m.MoveFolderID != folderF1 {
		t.Fatalf("to a folder: %+v %v", m, err)
	}
	if m, err := DecodeClient([]byte(`{"type":"design.move","id":"m",` + ids + `,"folderId":null}`)); err != nil || m.MoveFolderID != nil {
		t.Fatalf("to Unfiled: %+v %v", m, err)
	}
	for _, bad := range []string{
		`{"type":"design.move","id":"m",` + ids + `}`,
		`{"type":"design.move","id":"m",` + ids + `,"folderId":7}`,
		`{"type":"design.move","id":"m","designIds":null,"folderId":null,"expectedCatalogVersion":1}`,
		`{"type":"design.move","id":"m","designIds":[null],"folderId":null,"expectedCatalogVersion":1}`,
		`{"type":"design.move","id":"m","designIds":["x"],"folderId":null}`,
	} {
		if _, err := DecodeClient([]byte(bad)); err == nil {
			t.Errorf("accepted %s", bad)
		}
	}
}

func TestDesignRequestsWithTheWrongShapeAreMalformed(t *testing.T) {
	for _, bad := range []string{
		`{"type":"design.get","id":"x"}`,
		`{"type":"design.get","id":"x","designId":null}`,
		`{"type":"design.list","id":"x","cursor":null}`,
		`{"type":"design.list","id":"x","cursor":3}`,
		`{"type":"design.import","id":"x","agentId":"a1"}`,
		`{"type":"design.save","id":"x","designId":"` + kyoto + `","expectedContentRev":-1,"document":"PA=="}`,
		`{"type":"design.save","id":"x","designId":"` + kyoto + `","expectedContentRev":1.5,"document":"PA=="}`,
		`{"type":"design.save","id":"x","designId":"` + kyoto + `","expectedContentRev":1,"document":"not base64!"}`,
		`{"type":"design.save","id":"x","designId":"` + kyoto + `","expectedContentRev":1}`,
		`{"type":"design.folder.create","id":"x","createId":"` + folderF1 + `","name":"A"}`,
		`{"type":"design.folder.create","id":"x","createId":"` + folderF1 + `","name":"A","expectedCatalogVersion":1,"designIds":null}`,
		`{"type":"design.folder.rename","id":"x","folderId":"` + folderF1 + `","expectedCatalogVersion":1}`,
		`{"type":"design.folder.delete","id":"x","folderId":null,"expectedCatalogVersion":1}`,
	} {
		if _, err := DecodeClient([]byte(bad)); err == nil {
			t.Errorf("accepted %s", bad)
		}
	}
}

func TestADocumentJustOverTheBudgetStillDecodesSoTheStoreCanRefuseItByName(t *testing.T) {
	doc := strings.Repeat("a", MaxDesignDocument+1)
	raw, _ := json.Marshal(map[string]any{"type": "design.save", "id": "x", "designId": kyoto, "expectedContentRev": 1, "document": []byte(doc)})
	m, err := DecodeClient(raw)
	if err != nil || len(m.Document) != MaxDesignDocument+1 {
		t.Fatalf("%d bytes, %v", len(m.Document), err)
	}
}

func TestOnlyTheDesignAckCarriesDesignFields(t *testing.T) {
	got, _ := json.Marshal(NewAck("p1"))
	if string(got) != `{"type":"ack","id":"p1"}` {
		t.Fatalf("%s", got)
	}
}
