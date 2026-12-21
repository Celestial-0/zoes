package sim

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/mingo023/zoes-device/device"

	"pocketd/internal/mcp"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

func send(s *Service, method, route string, body any) (int, string) {
	b, _ := json.Marshal(body)
	w := httptest.NewRecorder()
	s.ServeHTTP(w, httptest.NewRequest(method, s.Path(true)+route, strings.NewReader(string(b))))
	var got worded
	if w.Code == http.StatusOK {
		json.Unmarshal(w.Body.Bytes(), &got)
		return w.Code, got.Text
	}
	return w.Code, w.Body.String()
}

// screen is a marked screen with one note a text, numbered from n.
func screen(n int, texts ...string) map[string]any {
	var notes []map[string]any
	for i, text := range texts {
		on := Target{Type: "android.widget.Button", Label: "Pay", Frame: device.Rect{X: .25, Y: .5, W: .5, H: .25}}
		notes = append(notes, map[string]any{"n": n + i, "text": text, "on": on})
	}
	return map[string]any{"id": "emulator-5554", "device": "avd:Pixel_9", "name": "Pixel 9", "picture": append(pngMagic, 1), "notes": notes}
}

func TestNotesPinnedAreWordedForTheAgentWithTheMarkedScreen(t *testing.T) {
	s, _ := desk(t)
	code, text := send(s, http.MethodPost, "api/notes", screen(1, "Make it blue", " Too close to the edge "))
	if code != http.StatusOK {
		t.Fatalf("%d %s", code, text)
	}
	for _, want := range []string{"2 notes on the screen of Pixel 9 (device emulator-5554)", `Note 1, on Button "Pay": Make it blue`, "Note 2, on Button \"Pay\": Too close to the edge\n"} {
		if !strings.Contains(text, want) {
			t.Errorf("no %q in %s", want, text)
		}
	}
	_, after, _ := strings.Cut(text, "screenshot: ")
	path, _, _ := strings.Cut(after, "\n")
	if b, err := os.ReadFile(path); err != nil || len(b) != len(pngMagic)+1 {
		t.Fatalf("%q holds %d bytes: %v", path, len(b), err)
	}
}

func TestNotesThatDontFitAreRefusedWhole(t *testing.T) {
	s, _ := desk(t)
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue"))
	for why, bad := range map[string]map[string]any{"note 1 already": screen(1, "Again"), "is empty": screen(2, "Fine", " "), "No notes": screen(2)} {
		if code, text := send(s, http.MethodPost, "api/notes", bad); code == http.StatusOK || !strings.Contains(text, why) {
			t.Errorf("%s: %d %s", why, code, text)
		}
	}
	if shots, _ := filepath.Glob(filepath.Join(s.shots(), "*")); len(s.notes.list) != 1 || len(shots) != 1 {
		t.Errorf("%v with %v", s.notes.list, shots)
	}
}

func TestANoteAnAgentClosedSaysWhatItDidUntilItIsReopened(t *testing.T) {
	s, _ := desk(t)
	s.hub.List(t.Context())
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue"))
	refused(t, ask(s, "a", "device_note_close", `{"note":7,"status":"fixed","reply":"Done"}`), "no note 7")
	ok(t, ask(s, "a", "device_note_close", `{"note":1,"status":"fixed","reply":"It is blue now"}`))
	if n := s.notes.list[0]; n.State != noteFixed || n.Reply != "It is blue now" || n.By != "Chat a" {
		t.Fatalf("%+v", n)
	}
	if out, _ := run(t, s, nil, "device_notes", `{}`); strings.Contains(string(asJSON(out)), "blue") {
		t.Errorf("a closed note is still told: %s", asJSON(out))
	}
	if _, text := send(s, http.MethodPost, "api/notes/1/reopen", nil); !strings.Contains(text, "isn't fixed yet") {
		t.Errorf("reopened as %q", text)
	}
	if out, _ := run(t, s, nil, "device_notes", `{}`); !strings.Contains(string(asJSON(out)), "Make it blue") {
		t.Errorf("a reopened note isn't told: %s", asJSON(out))
	}
}

func asJSON(v any) []byte { b, _ := json.Marshal(v); return b }

func TestANoteNamesItsEmulatorByTheSerialItHasNow(t *testing.T) {
	s, p := desk(t)
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue"))
	p.list = []device.Info{{ID: "emulator-5560", Name: "Pixel 9", Kind: device.Emulator, Platform: device.Android, Booted: true}}
	if out, _ := run(t, s, nil, "device_notes", `{}`); !strings.Contains(string(asJSON(out)), `"device":"emulator-5560"`) {
		t.Errorf("%s", asJSON(out))
	}
	p.list = nil
	if out, _ := run(t, s, nil, "device_notes", `{}`); !strings.Contains(string(asJSON(out)), `"device":"avd:Pixel_9"`) {
		t.Errorf("while off: %s", asJSON(out))
	}
}

func TestNotesOutlivePocketdAndAreRemovedWithTheirPicture(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	s, _ := desk(t)
	ok(t, s.Keep(db))
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue", "Bigger"))
	ok(t, ask(s, "a", "device_note_close", `{"note":2,"status":"needs_user","reply":"How big?"}`))
	again, _ := desk(t)
	ok(t, again.Keep(db))
	if l := again.notes.list; len(l) != 2 || l[0].State != noteOpen || l[1].State != noteAsks || l[1].Reply != "How big?" {
		t.Fatalf("%+v", l)
	}
	picture := again.notes.list[0].Picture
	send(again, http.MethodDelete, "api/notes/1", nil)
	if _, err := os.Stat(picture); err != nil {
		t.Errorf("note 2 lost its picture: %v", err)
	}
	send(again, http.MethodDelete, "api/notes/2", nil)
	if _, err := os.Stat(picture); err == nil {
		t.Error("the picture of no note is kept")
	}
	last, _ := desk(t)
	ok(t, last.Keep(db))
	if len(last.notes.list) != 0 {
		t.Errorf("%+v", last.notes.list)
	}
}

func TestANotesNumberIsNeverGivenAgain(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	s, _ := desk(t)
	ok(t, s.Keep(db))
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue", "Bigger"))
	send(s, http.MethodDelete, "api/notes/2", nil)
	if code, text := send(s, http.MethodPost, "api/notes", screen(2, "Another")); code == http.StatusOK || !strings.Contains(text, "note 2 already") {
		t.Fatalf("the number of a removed note was given again: %d %s", code, text)
	}
	if k, _ := s.notes.now(); k.(kept).Last != 2 || len(k.(kept).Notes) != 1 {
		t.Fatalf("the page is told %+v", k)
	}
	again, _ := desk(t)
	ok(t, again.Keep(db))
	if code, text := send(again, http.MethodPost, "api/notes", screen(2, "Another")); code == http.StatusOK {
		t.Fatalf("pocketd forgot the number as it started again: %s", text)
	}
	if code, text := send(again, http.MethodPost, "api/notes", screen(3, "Another")); code != http.StatusOK {
		t.Fatalf("%d %s", code, text)
	}
	send(again, http.MethodDelete, "api/notes/1", nil)
	send(again, http.MethodDelete, "api/notes/3", nil)
	last, _ := desk(t)
	ok(t, last.Keep(db))
	var rows int
	ok(t, db.QueryRow(`SELECT COUNT(*) FROM device_notes`).Scan(&rows))
	if len(last.notes.list) != 0 || last.notes.last != 3 || rows != 1 {
		t.Fatalf("%+v after %d, in %d rows", last.notes.list, last.notes.last, rows)
	}
}

// reads is the open notes agent is told of, as text.
func reads(t *testing.T, s *Service, agent string) string {
	t.Helper()
	list := s.Tools()
	i := slices.IndexFunc(list, func(m mcp.Tool) bool { return m.Name == "device_notes" })
	out, err := list[i].Run(t.Context(), &mcp.Call{Host: &agentHost{}, Args: json.RawMessage(`{}`), Caller: proto.AgentSummary{ID: agent}})
	ok(t, err)
	return string(asJSON(out))
}

func TestANoteIsReadAndClosedOnlyByTheAgentOfTheChatItWentTo(t *testing.T) {
	s, _ := desk(t)
	s.hub.List(t.Context())
	send(s, http.MethodPost, "api/notes", screen(1, "Make it blue", "Bigger"))
	if got := reads(t, s, "b"); !strings.Contains(got, "Make it blue") || !strings.Contains(got, "Bigger") {
		t.Fatalf("notes no chat was told of are any agent's: %s", got)
	}
	if code, text := send(s, http.MethodPost, "api/notes/told", map[string]any{"notes": []int{1}, "chat": "a"}); code != http.StatusOK {
		t.Fatalf("%d %s", code, text)
	}
	if got := reads(t, s, "a"); !strings.Contains(got, "Make it blue") || !strings.Contains(got, "Bigger") {
		t.Errorf("the chat that was told reads %s", got)
	}
	if got := reads(t, s, "b"); strings.Contains(got, "Make it blue") || !strings.Contains(got, "Bigger") {
		t.Errorf("another chat reads %s", got)
	}
	refused(t, ask(s, "b", "device_note_close", `{"note":1,"status":"fixed","reply":"Done"}`), "another chat")
	if n := s.notes.list[0]; n.State != noteOpen {
		t.Fatalf("another chat's agent closed it: %+v", n)
	}
	ok(t, ask(s, "a", "device_note_close", `{"note":1,"status":"fixed","reply":"Done"}`))
	if _, text := send(s, http.MethodPost, "api/notes/1/reopen", nil); !strings.Contains(text, "isn't fixed yet") {
		t.Errorf("reopened as %q", text)
	}
	send(s, http.MethodPost, "api/notes/told", map[string]any{"notes": []int{1}, "chat": "b"})
	if got := reads(t, s, "b"); !strings.Contains(got, "Make it blue") {
		t.Errorf("reopened and told to another chat, it reads %s", got)
	}
	if code, _ := send(s, http.MethodPost, "api/notes/told", map[string]any{"notes": []int{1}}); code == http.StatusOK {
		t.Error("notes were given to no chat")
	}
}

func TestOnlyTheOwnersPageReachesTheNotes(t *testing.T) {
	s, _ := desk(t)
	if code, _ := get(t, s, http.MethodGet, s.Path(false)+"api/notes"); code == http.StatusOK {
		t.Error("a peer that only drives reads the notes")
	}
}
