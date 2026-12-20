package sim

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestOnlyThePathWithTheTokenServesThePage(t *testing.T) {
	s := New(t.TempDir())
	t.Cleanup(func() { s.Close() })
	for path, want := range map[string]int{
		s.Path():                     http.StatusOK,
		s.Path() + "app.js":          http.StatusOK,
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
	s := New(t.TempDir())
	t.Cleanup(func() { s.Close() })
	w := httptest.NewRecorder()
	s.ServeHTTP(w, httptest.NewRequest(http.MethodGet, s.Path()+"api/setup", nil))
	if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), "requirements") {
		t.Fatalf("%d %s", w.Code, w.Body)
	}
}

func TestEveryDeviceToolIsListedForAgents(t *testing.T) {
	s := New(t.TempDir())
	t.Cleanup(func() { s.Close() })
	names := map[string]bool{}
	for _, tool := range s.Tools() {
		names[tool.Name] = true
		if tool.Run == nil || tool.Group == "" {
			t.Errorf("%s isn't runnable", tool.Name)
		}
	}
	for _, want := range []string{"device_list", "device_screenshot", "device_tap", "device_settings"} {
		if !names[want] {
			t.Errorf("missing %s", want)
		}
	}
}
