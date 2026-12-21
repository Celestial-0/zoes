package sim

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/mingo023/zoes-device/device"
)

func (p *phones) Shutdown(context.Context, string) error { return nil }
func (p *phones) Erase(_ context.Context, id string) (string, error) {
	return "avd:" + id, nil
}
func (p *phones) Offer(context.Context) device.Offer {
	return device.Offer{Platform: device.Android, Name: "Pixel 9", OS: "16"}
}
func (p *phones) Create(context.Context) (device.Info, error) {
	p.list = append(p.list, device.Info{ID: "avd:New", Name: "Pixel 9", Platform: device.Android})
	return p.list[len(p.list)-1], nil
}

func TestADeviceTurnedOffIsNoLongerItsAgents(t *testing.T) {
	s, _ := desk(t)
	ok(t, ask(s, "a", "device_press", home))
	userDoes(t, s, "U1", "erase", "")
	ok(t, ask(s, "b", "device_press", home))
	refused(t, ask(s, "a", "device_shutdown", `{}`), `"Chat b" is using this device`)
	ok(t, ask(s, "b", "device_shutdown", `{"device":"U1"}`))
	ok(t, ask(s, "a", "device_press", home))
}

func TestADeviceIsMadeOnTheMachineAskedFor(t *testing.T) {
	s, l, there := here(t)
	made := func(query string) int {
		w := httptest.NewRecorder()
		s.ServeHTTP(w, httptest.NewRequest(http.MethodPost, s.Path(true)+"api/new"+query, strings.NewReader(`{"platform":"android"}`)))
		return w.Code
	}
	if code := made("?machine=mac"); code != http.StatusOK || len(there.list) != 2 {
		t.Fatalf("%d, %v", code, there.list)
	}
	if code := made(""); code != http.StatusOK || len(there.list) != 2 {
		t.Fatalf("made here: %d, and %v there", code, there.list)
	}
	if code, b := get(t, s, http.MethodGet, s.Path(true)+"api/new?machine=mac"); code != http.StatusOK || !strings.Contains(string(b), `"Pixel 9"`) {
		t.Fatalf("%d %s", code, b)
	}
	delete(l.agents, "mac")
	if code := made("?machine=mac"); code != http.StatusNotFound || len(there.list) != 2 {
		t.Fatalf("a machine no longer linked: %d", code)
	}
}
