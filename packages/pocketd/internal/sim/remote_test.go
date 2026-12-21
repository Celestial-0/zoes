package sim

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"image"
	"image/png"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"

	"pocketd/internal/mcp"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
)

// phones is a backend whose devices show one button and remember what was pressed.
type phones struct {
	list    []device.Info
	pressed chan string
}

func (p *phones) Platform() device.Platform                   { return device.Android }
func (p *phones) Available(context.Context) error             { return nil }
func (p *phones) List(context.Context) ([]device.Info, error) { return p.list, nil }
func (p *phones) Open(_ context.Context, id string) (device.Session, error) {
	return &phone{device.Info{ID: id, Name: "Pixel", Platform: device.Android, Booted: true}, p}, nil
}

type phone struct {
	info device.Info
	of   *phones
}

func (p *phone) Info() device.Info     { return p.info }
func (p *phone) Screen() device.Screen { return device.Screen{Width: 100, Height: 200} }
func (p *phone) OpenStream(context.Context, device.StreamOptions) (device.Stream, error) {
	return nil, device.ErrUnsupported
}
func (p *phone) Touch(context.Context, device.Touch) error { return nil }
func (p *phone) Press(_ context.Context, b device.Button) error {
	if b == device.Back {
		return device.ErrUnsupported
	}
	p.of.pressed <- p.info.ID + " " + string(b)
	return nil
}
func (p *phone) Type(context.Context, string) error { return nil }
func (p *phone) Screenshot(context.Context) ([]byte, error) {
	var b bytes.Buffer
	err := png.Encode(&b, image.NewRGBA(image.Rect(0, 0, 10, 20)))
	return b.Bytes(), err
}
func (p *phone) UI(context.Context) ([]device.Element, error) {
	return []device.Element{{Type: "button", Label: "Save", Enabled: true}}, nil
}
func (p *phone) Close() error { return nil }

// links is linked machines reached in memory.
type links struct {
	to     map[string]*Service
	agents map[string]string
	dial   func(id string) (net.Conn, error)
}

func (l *links) Online() []Machine {
	var out []Machine
	for id := range l.agents {
		out = append(out, Machine{ID: id, Name: strings.ToUpper(id)})
	}
	slices.SortFunc(out, func(a, b Machine) int { return strings.Compare(a.ID, b.ID) })
	return out
}
func (l *links) Agents(id string) string { return l.agents[id] }
func (l *links) Dial(id string) (net.Conn, error) {
	if l.dial != nil {
		return l.dial(id)
	}
	here, there := net.Pipe()
	go l.to[id].Tunnel(there)
	return here, nil
}

// here is a machine with no device of its own linked to mac, which has one.
func here(t *testing.T) (*Service, *links, *phones) {
	t.Helper()
	p := &phones{list: []device.Info{{ID: "U1", Name: "Pixel", Platform: device.Android, Booted: true}}, pressed: make(chan string, 8)}
	mac, s := serve(t.TempDir(), hub.New(p)), serve(t.TempDir(), hub.New(&phones{}))
	t.Cleanup(func() { mac.Close(); s.Close() })
	l := &links{to: map[string]*Service{"mac": mac}, agents: map[string]string{"mac": "run"}}
	s.Machines = l
	return s, l, p
}

func get(t *testing.T, h http.Handler, method, path string) (int, []byte) {
	t.Helper()
	w := httptest.NewRecorder()
	h.ServeHTTP(w, httptest.NewRequest(method, path, nil))
	return w.Code, w.Body.Bytes()
}

type listing struct {
	Devices  []placed
	Machines []Machine
}

func list(t *testing.T, s *Service, own bool) listing {
	t.Helper()
	_, b := get(t, s, http.MethodGet, s.Path(own)+"api/devices")
	var l listing
	if err := json.Unmarshal(b, &l); err != nil {
		t.Fatalf("%v in %s", err, b)
	}
	return l
}

func TestALinkedMachinesDevicesAreListedWithWhereTheyAre(t *testing.T) {
	s, _, _ := here(t)
	got := list(t, s, true)
	if len(got.Devices) != 1 || got.Devices[0].ID != "mac~U1" || got.Devices[0].Machine != "mac" || got.Machines[0].Name != "MAC" {
		t.Fatalf("%+v", got)
	}
}

func TestAPeerThatOnlyDrivesReachesNoLinkedMachine(t *testing.T) {
	s, _, _ := here(t)
	if got := list(t, s, false); len(got.Devices) != 0 || len(got.Machines) != 0 {
		t.Fatalf("%+v", got)
	}
	if code, b := get(t, s, http.MethodGet, s.Path(false)+"api/devices/mac~U1/ui"); code != http.StatusNotFound {
		t.Fatalf("%d %s", code, b)
	}
}

func TestARequestForALinkedMachinesDeviceIsAnsweredThere(t *testing.T) {
	s, _, _ := here(t)
	if code, b := get(t, s, http.MethodGet, s.Path(true)+"api/devices/mac~U1/ui"); code != http.StatusOK || !strings.Contains(string(b), "Save") {
		t.Fatalf("%d %s", code, b)
	}
}

func TestAScreenshotTakenThereIsKeptHere(t *testing.T) {
	s, _, _ := here(t)
	_, b := get(t, s, http.MethodPost, s.Path(true)+"api/devices/mac~U1/screenshot")
	var shot struct{ Path string }
	json.Unmarshal(b, &shot)
	if !strings.HasPrefix(shot.Path, s.shots()) {
		t.Fatalf("%s isn't here", b)
	}
	if png, err := os.ReadFile(shot.Path); err != nil || !bytes.HasPrefix(png, []byte("\x89PNG")) {
		t.Fatalf("%v %q", err, png)
	}
}

func TestTheStreamsSocketReachesTheOtherMachineAndOnlyFromItsOwnPage(t *testing.T) {
	s, _, _ := here(t)
	srv := httptest.NewServer(s)
	defer srv.Close()
	at := srv.URL + s.Path(true) + "api/devices/mac~U1/stream"
	c, _, err := websocket.Dial(t.Context(), at, &websocket.DialOptions{HTTPHeader: http.Header{"Origin": {srv.URL}}})
	if err != nil {
		t.Fatal(err)
	}
	defer c.CloseNow()
	if _, b, err := c.Read(t.Context()); err != nil || !strings.Contains(string(b), `"id":"U1"`) {
		t.Fatalf("%v %s", err, b)
	}
	if _, res, err := websocket.Dial(t.Context(), at, &websocket.DialOptions{HTTPHeader: http.Header{"Origin": {"https://example.com"}}}); err == nil || res.StatusCode != http.StatusForbidden {
		t.Fatalf("%v", err)
	}
}

func TestAMachineThatCantShowItsDevicesSaysWhy(t *testing.T) {
	s, l, _ := here(t)
	l.dial = func(string) (net.Conn, error) { return nil, errors.New("Update Zoes there to use its devices") }
	if got := list(t, s, true); len(got.Devices) != 0 || got.Machines[0].Error != "Update Zoes there to use its devices" {
		t.Fatalf("%+v", got)
	}
}

func TestASlowMachineDoesNotHoldTheList(t *testing.T) {
	s, l, _ := here(t)
	l.agents["slow"] = "run"
	mac := l.to["mac"]
	l.dial = func(id string) (net.Conn, error) {
		here, there := net.Pipe()
		if id == "mac" {
			go mac.Tunnel(there)
		}
		return here, nil
	}
	start := time.Now()
	got := list(t, s, true)
	if took := time.Since(start); took > 4*pageWait {
		t.Fatalf("took %v", took)
	}
	if len(got.Devices) != 1 || len(got.Machines) != 2 {
		t.Fatalf("%+v", got)
	}
}

func TestADeviceStaysListedThroughALateAnswer(t *testing.T) {
	s, l, _ := here(t)
	list(t, s, true)
	s.listWait = 50 * time.Millisecond
	l.dial = func(string) (net.Conn, error) { here, _ := net.Pipe(); return here, nil }
	s.linkedTo("mac").http.CloseIdleConnections()
	if got := list(t, s, true); len(got.Devices) != 1 || got.Machines[0].Error != errLate.Error() {
		t.Fatalf("%+v", got)
	}
}

func TestADeviceStaysListedThroughAnAnswerCutShort(t *testing.T) {
	s, l, _ := here(t)
	list(t, s, true)
	s.listWait = 50 * time.Millisecond
	l.dial = func(string) (net.Conn, error) {
		here, there := net.Pipe()
		go func() {
			if _, err := http.ReadRequest(bufio.NewReader(there)); err == nil {
				there.Write([]byte("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 64\r\n\r\n{\"devices\":"))
			}
		}()
		return here, nil
	}
	s.linkedTo("mac").http.CloseIdleConnections()
	if got := list(t, s, true); len(got.Devices) != 1 || got.Machines[0].Error != errLate.Error() {
		t.Fatalf("%+v", got)
	}
}

func TestAnIDWithATildeOfNoLinkedMachineIsThisMachines(t *testing.T) {
	s, _, _ := here(t)
	if m, id := s.place("avd:My~Phone"); m != "" || id != "avd:My~Phone" {
		t.Fatalf("%q %q", m, id)
	}
}

// agentHost answers AuthorizeMachine as the user would.
type agentHost struct {
	mcp.Host
	asked int
	no    bool
}

func (h *agentHost) AuthorizeMachine(context.Context, string, string, string, string, bool) (string, error) {
	h.asked++
	if h.no {
		return "", &orch.Failure{Code: orch.CodeForbidden, Message: "Machine request denied"}
	}
	return "ask", nil
}

func run(t *testing.T, s *Service, h mcp.Host, name, args string) (any, error) {
	t.Helper()
	i := slices.IndexFunc(s.Tools(), func(m mcp.Tool) bool { return m.Name == name })
	return s.Tools()[i].Run(t.Context(), &mcp.Call{Host: h, Caller: proto.AgentSummary{ID: "a1"}, Args: json.RawMessage(args)})
}

func TestAnAgentsToolRunsWhereTheDeviceIs(t *testing.T) {
	s, _, p := here(t)
	h := &agentHost{}
	if _, err := run(t, s, h, "device_press", `{"device":"mac~U1","button":"home"}`); err != nil {
		t.Fatal(err)
	}
	if got := <-p.pressed; got != "U1 home" {
		t.Fatal(got)
	}
	out, err := run(t, s, h, "device_screenshot", `{"device":"mac~U1"}`)
	if shot, _ := out.(map[string]string); err != nil || !strings.HasPrefix(shot["path"], s.shots()) {
		t.Fatalf("%v %v", out, err)
	}
	if out, err := run(t, s, h, "device_ui", `{"device":"mac~U1"}`); err != nil || !strings.Contains(out.(string), "Save") {
		t.Fatalf("%v %v", out, err)
	}
	if _, err := run(t, s, h, "device_press", `{"device":"mac~U1","button":"back"}`); err == nil || err.Error() != device.ErrUnsupported.Error() {
		t.Fatalf("a refusal there came as %v", err)
	}
}

func TestTheUserIsAskedOnceForAnAgentOnAMachineAndAgainWhenTheyChangeWhatItMay(t *testing.T) {
	s, l, _ := here(t)
	l.agents["mac"] = "ask"
	h := &agentHost{}
	ui := func() error { _, err := run(t, s, h, "device_ui", `{"device":"mac~U1"}`); return err }
	for range 2 {
		if err := ui(); err != nil || h.asked != 1 {
			t.Fatalf("%v, asked %d times", err, h.asked)
		}
	}
	l.agents["mac"] = "nothing"
	if ui() == nil {
		t.Fatal("used a machine closed to agents")
	}
	l.agents["mac"] = "run"
	if ui() != nil || h.asked != 2 {
		t.Fatalf("asked %d times", h.asked)
	}
	s.Closed("a1")
	if ui() != nil || h.asked != 3 {
		t.Fatalf("asked %d times", h.asked)
	}
}

func TestAMachineClosedToAgentsAndOpenedAsItWasAsksAgain(t *testing.T) {
	s, l, _ := here(t)
	l.agents["mac"] = "ask"
	h := &agentHost{}
	ui := func() error { _, err := run(t, s, h, "device_ui", `{"device":"mac~U1"}`); return err }
	if err := ui(); err != nil || h.asked != 1 {
		t.Fatalf("%v, asked %d times", err, h.asked)
	}
	l.agents["mac"] = "nothing"
	if ui() == nil {
		t.Fatal("used a machine closed to agents")
	}
	l.agents["mac"] = "ask"
	if err := ui(); err != nil || h.asked != 2 {
		t.Fatalf("%v, asked %d times", err, h.asked)
	}
}

func TestARefusedMachineIsNotUsed(t *testing.T) {
	s, _, p := here(t)
	if _, err := run(t, s, &agentHost{no: true}, "device_press", `{"device":"mac~U1","button":"home"}`); err == nil || len(p.pressed) != 0 {
		t.Fatalf("%v", err)
	}
}

func TestAnAgentIsNotToldOfAMachineClosedToAgents(t *testing.T) {
	s, l, _ := here(t)
	seen := func() string {
		out, err := run(t, s, &agentHost{}, "device_list", `{}`)
		if err != nil {
			t.Fatal(err)
		}
		b, _ := json.Marshal(out)
		return string(b)
	}
	if got := seen(); !strings.Contains(got, "mac~U1") {
		t.Fatal(got)
	}
	l.agents["mac"] = "nothing"
	if got := seen(); strings.Contains(got, "mac~") || strings.Contains(got, "MAC") {
		t.Fatal(got)
	}
}
