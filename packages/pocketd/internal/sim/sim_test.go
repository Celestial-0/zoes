package sim

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strings"
	"testing"

	"pocketd/internal/mcp"
)

func TestOnlyThePathWithTheTokenServesThePage(t *testing.T) {
	s := New(t.TempDir(), os.Environ)
	t.Cleanup(func() { s.Close() })
	for path, want := range map[string]int{
		s.Path(false):                http.StatusOK,
		s.Path(false) + "app.js":     http.StatusOK,
		Prefix + "wrong/":            http.StatusNotFound,
		Prefix + "wrong/api/devices": http.StatusNotFound,
	} {
		w := httptest.NewRecorder()
		s.ServeHTTP(w, httptest.NewRequest(http.MethodGet, path, nil))
		if w.Code != want {
			t.Errorf("%s: %d, want %d", path, w.Code, want)
		}
	}
}

func TestThePageAsksForDevicesUnderItsOwnPath(t *testing.T) {
	s := New(t.TempDir(), os.Environ)
	t.Cleanup(func() { s.Close() })
	w := httptest.NewRecorder()
	s.ServeHTTP(w, httptest.NewRequest(http.MethodGet, s.Path(false)+"api/setup", nil))
	if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), "requirements") {
		t.Fatalf("%d %s", w.Code, w.Body)
	}
}

func TestEveryDeviceToolIsListedForAgents(t *testing.T) {
	s := New(t.TempDir(), os.Environ)
	t.Cleanup(func() { s.Close() })
	names := map[string]bool{}
	for _, tool := range s.Tools() {
		names[tool.Name] = true
		if tool.Run == nil || tool.Group == "" {
			t.Errorf("%s isn't runnable", tool.Name)
		}
	}
	for _, want := range []string{"device_list", "device_screenshot", "device_tap", "device_settings", "device_logs", "device_crashes", "device_apps", "device_install", "device_open_app", "device_close_app", "device_shutdown", "device_notes", "device_note_close", "device_key", "device_tests", "device_test_run", "device_test_record"} {
		if !names[want] {
			t.Errorf("missing %s", want)
		}
	}
}

// Against a booted device: ZOES_DEVICE_ID=<udid or serial> go test ./internal/sim -run Agent.
func TestAnAgentsToolsReachABootedDevice(t *testing.T) {
	id := os.Getenv("ZOES_DEVICE_ID")
	if id == "" {
		t.Skip("set ZOES_DEVICE_ID to a booted device")
	}
	s := New(t.TempDir(), os.Environ)
	t.Cleanup(func() { s.Close() })
	run := func(name string) any {
		i := slices.IndexFunc(s.Tools(), func(m mcp.Tool) bool { return m.Name == name })
		out, err := s.Tools()[i].Run(t.Context(), &mcp.Call{Args: json.RawMessage(`{"device":"` + id + `"}`)})
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		return out
	}
	shot, _ := run("device_screenshot").(map[string]string)
	if b, err := os.ReadFile(shot["path"]); err != nil || len(b) < 1000 {
		t.Fatalf("screenshot of %d bytes: %v", len(b), err)
	}
	if ui, _ := run("device_ui").(string); !strings.Contains(ui, "x=") {
		t.Fatalf("no elements in %q", ui)
	}
}
