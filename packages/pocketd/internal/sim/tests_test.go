package sim

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"image"
	"image/png"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"testing/synctest"
	"time"

	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"

	"pocketd/internal/mcp"
	"pocketd/internal/proto"
	"pocketd/internal/statedb/dbtest"
)

// shop is a device with one app: a name and a password to sign in with, and a button that crashes it. On an iPhone
// "Sign in" is below what shows, and the app goes by another id.
type shop struct {
	info device.Info
	app  string

	mu                 sync.Mutex
	at                 string
	name, word         string
	focus              *string
	scrolled           float64
	down               device.Touch
	opened, pid, woken int
	crashes            []device.Crash
	// signs is how long signing in takes, and greets what it says then.
	signs  time.Duration
	greets string
	// crashed is what the device does with the app once it crashed: "" closes it, "reopens" starts it again, and "asks"
	// leaves its process until the user answers.
	crashed string
	// fades is how long the screen the home button leaves still shows, as while an iPhone's icons fly in.
	fades time.Duration
	// left is the app's screen when the home button was pressed, where its icon takes it back while it still runs.
	left string
	// touching is a finger being down.
	touching bool
	// pin has the password's field say nothing of itself but that it hides what is typed, as many a PIN's.
	pin bool
	// unlisted is the device not listing the app, as with those it came with.
	unlisted bool
	// lazy is the screen telling only of what shows, as a long list does.
	lazy bool
}

func newShop(p device.Platform) *shop {
	s := &shop{info: device.Info{ID: "U1", Name: "Pixel", Platform: p, Kind: device.Physical, Booted: true}, app: "dev.shop", at: "home", signs: 3 * time.Second, greets: "Welcome, "}
	if p == device.IOS {
		s.info.ID, s.info.Name, s.app = "I1", "iPhone", "com.shop.ios"
	}
	return s
}

func (s *shop) Platform() device.Platform                            { return s.info.Platform }
func (s *shop) Available(context.Context) error                      { return nil }
func (s *shop) Open(context.Context, string) (device.Session, error) { return shopSession{s}, nil }
func (s *shop) List(context.Context) ([]device.Info, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	return []device.Info{s.info}, nil
}

type shopSession struct{ *shop }

func (s shopSession) Info() device.Info     { return s.info }
func (s shopSession) Screen() device.Screen { return device.Screen{Width: 100, Height: 200} }
func (s shopSession) Close() error          { return nil }
func (s shopSession) OpenStream(context.Context, device.StreamOptions) (device.Stream, error) {
	return nil, device.ErrUnsupported
}
func (s shopSession) Screenshot(context.Context) ([]byte, error) {
	var b bytes.Buffer
	err := png.Encode(&b, image.NewRGBA(image.Rect(0, 0, 10, 20)))
	return b.Bytes(), err
}

// UI takes a second, as an Android device does.
func (s shopSession) UI(context.Context) ([]device.Element, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !s.info.Booted {
		s.woken++
		return nil, device.ErrNotBooted
	}
	els := s.els()
	s.mu.Unlock()
	time.Sleep(time.Second)
	s.mu.Lock()
	return els, nil
}

func (s *shop) els() []device.Element {
	kind := func(v string) string {
		if s.info.Platform == device.IOS {
			return v
		}
		return "android.widget." + v
	}
	el := func(kind, label, id string, y float64) device.Element {
		return device.Element{Type: kind, Label: label, ID: id, Enabled: true, Frame: device.Rect{X: .1, Y: y - s.scrolled, W: .8, H: .06}}
	}
	all := []device.Element{{Type: "Screen", Label: "Shop", Enabled: true, Frame: device.Rect{W: 1, H: 1}}}
	switch s.at {
	case "home":
		return []device.Element{el("Icon", "Shop", "", .1)}
	case "in":
		return append(all, el("Text", s.greets+s.name, "", .2))
	}
	// The way back is called Shop too, as an iPhone's back button is called by the screen it goes back to.
	all = append(all, el("Icon", "Shop", "back", .05))
	button := .5
	if s.info.Platform == device.IOS {
		button = 1.2
	}
	word := el(kind("Field"), "Password", "word", .3)
	if s.pin {
		word.Label, word.ID, word.Secure = "", "", true
	}
	all = append(all, el(kind("Field"), "Name", "name", .2), word, el(kind("Button"), "Sign in", "", button), el(kind("Button"), "Explode", "", .7))
	if s.lazy {
		all = slices.DeleteFunc(all, func(e device.Element) bool { return e.Frame.Y+e.Frame.H <= 0 || e.Frame.Y >= 1 })
	}
	return all
}

func (s shopSession) Touch(_ context.Context, t device.Touch) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if t.Phase == device.Down {
		s.down = t
	}
	s.touching = t.Phase != device.Up
	if t.Phase != device.Up {
		return nil
	}
	if dy := s.down.Y - t.Y; max(dy, -dy) > .1 {
		if s.at == "sign" {
			s.scrolled = max(0, min(.6, s.scrolled+dy))
		}
		return nil
	}
	on := under(s.els(), t.X, t.Y)
	if s.pin && s.at == "sign" && hides(s.els(), t.X, t.Y) {
		s.focus = &s.word
		return nil
	}
	if on == nil {
		return nil
	}
	switch on.Label {
	case "Shop":
		switch {
		case on.ID == "back":
		case s.pid != 0 && s.left != "":
			s.at = s.left
		default:
			s.at, s.pid, s.name, s.word, s.scrolled, s.focus = "sign", 7, "", "", 0, nil
		}
	case "Name":
		s.focus = &s.name
	case "Password":
		s.focus = &s.word
	case "Sign in":
		if s.word == "hunter2" {
			time.AfterFunc(s.signs, func() {
				s.mu.Lock()
				defer s.mu.Unlock()
				s.at, s.scrolled = "in", 0
			})
		}
	case "Explode":
		switch s.crashed {
		case "reopens":
			s.at, s.pid = "sign", 8
		case "asks":
			s.at = "home"
		default:
			s.at, s.pid = "home", 0
		}
		s.crashes = append(s.crashes, device.Crash{ID: "new", App: s.app, What: "boom", Where: "Pay.swift:7"})
	}
	return nil
}

func (s shopSession) Type(_ context.Context, text string) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.focus != nil {
		*s.focus += text
	}
	return nil
}

func (s shopSession) Key(_ context.Context, k device.Key) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if k.Down && k.Code == "Backspace" && s.focus != nil && *s.focus != "" {
		*s.focus = (*s.focus)[:len(*s.focus)-1]
	}
	return nil
}

func (s shopSession) Press(_ context.Context, b device.Button) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if b == device.Home && s.at != "home" {
		s.left = s.at
	}
	if b == device.Home && s.fades > 0 {
		time.AfterFunc(s.fades, func() {
			s.mu.Lock()
			defer s.mu.Unlock()
			s.at = "home"
		})
	} else if b == device.Home {
		s.at = "home"
	}
	return nil
}

func (s shopSession) Installed(context.Context) ([]device.App, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.unlisted {
		return nil, nil
	}
	return []device.App{{ID: s.app, Name: "Shop", PID: s.pid}}, nil
}
func (s shopSession) Install(context.Context, string) (string, error) {
	return "", device.ErrUnsupported
}
func (s shopSession) Uninstall(context.Context, string) error { return nil }
func (s shopSession) Terminate(context.Context, string) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.at, s.pid, s.left = "home", 0, ""
	return nil
}

// WatchApps tells the app in front once, which is all a recording asks.
func (s shopSession) WatchApps(ctx context.Context) (<-chan device.App, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	ch := make(chan device.App, 1)
	if s.at == "home" {
		ch <- device.App{ID: "launcher", Name: "Home", Home: true}
	} else {
		ch <- device.App{ID: s.app, Name: "Shop", PID: s.pid}
	}
	go func() {
		<-ctx.Done()
		close(ch)
	}()
	return ch, nil
}
func (s shopSession) AppIcon(context.Context, string) ([]byte, error) { return nil, device.ErrNotFound }
func (s shopSession) Usage(context.Context, device.App) (device.Usage, error) {
	return device.Usage{}, nil
}
func (s shopSession) Launch(_ context.Context, id string) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if id != s.app {
		return device.ErrNotFound
	}
	s.at, s.pid, s.name, s.word, s.scrolled, s.focus = "sign", 7, "", "", 0, nil
	s.opened++
	return nil
}
func (s shopSession) Logs(context.Context, device.LogAsk, func(device.Line)) error { return nil }
func (s shopSession) Crashes(context.Context) ([]device.Crash, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	return slices.Clone(s.crashes), nil
}

// shops is a machine with the shop on a Pixel and, through a Mac linked to it, on an iPhone. Time is the bubble's.
func shops(t *testing.T) (s *Service, pixel, iphone *shop) {
	t.Helper()
	pixel, iphone = newShop(device.Android), newShop(device.IOS)
	s = serve(t.TempDir(), hub.New(pixel))
	mac := serve(t.TempDir(), hub.New(iphone))
	s.Machines = &links{to: map[string]*Service{"mac": mac}, agents: map[string]string{"mac": "run"}}
	t.Cleanup(func() {
		for _, r := range s.tests.recs {
			r.stop()
		}
		s.mu.Lock()
		for _, l := range s.linked {
			l.http.CloseIdleConnections()
		}
		s.mu.Unlock()
		s.Close()
		mac.Close()
		time.Sleep(time.Hour)
	})
	return s, pixel, iphone
}

func testDo(t *testing.T, s *Service, do string, v map[string]any) error {
	t.Helper()
	code, why := send(s, http.MethodPost, "api/tests/"+do, v)
	if code != http.StatusOK {
		return errors.New(why)
	}
	return nil
}

func onPixel(with ...any) map[string]any {
	v := map[string]any{"device": "U1"}
	for i := 0; i < len(with); i += 2 {
		v[with[i].(string)] = with[i+1]
	}
	return v
}

func steps(s *Service, id string) []string {
	r, err := s.tests.recording(id)
	if err != nil {
		return nil
	}
	s.tests.mu.Lock()
	defer s.tests.mu.Unlock()
	return said(r.Steps)
}

// signIn records signing in on the Pixel, and checks for the greeting.
func signIn(t *testing.T, s *Service) string {
	t.Helper()
	ok(t, testDo(t, s, "record", onPixel("app", "dev.shop", "appName", "Shop")))
	for _, st := range []Step{
		{Do: "tap", X: .5, Y: .23}, {Do: "type", Text: "an"}, {Do: "type", Text: "na"}, {Do: "key", Keys: []string{"Backspace"}}, {Do: "key", Keys: []string{"Backspace"}}, {Do: "type", Text: "a"},
		{Do: "tap", X: .5, Y: .33}, {Do: "type", Text: "hunter2"}, {Do: "tap", X: .5, Y: .53},
	} {
		ok(t, testDo(t, s, "step", onPixel("step", st)))
	}
	time.Sleep(10 * time.Second)
	ok(t, testDo(t, s, "step", onPixel("step", Step{Do: "see", X: .5, Y: .23})))
	ok(t, testDo(t, s, "save", onPixel("name", " Signing in ")))
	return s.tests.list[len(s.tests.list)-1].ID
}

func ended(s *Service, id string) Run {
	for range 200 {
		s.tests.mu.Lock()
		going := s.tests.going(id)
		s.tests.mu.Unlock()
		if going == nil {
			break
		}
		time.Sleep(time.Second)
	}
	s.tests.mu.Lock()
	defer s.tests.mu.Unlock()
	return *s.tests.runs[len(s.tests.runs)-1]
}

func TestWhatTheUserDoesBecomesStepsOnWhatWasThere(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		signIn(t, s)
		got := s.tests.list[0]
		want := []string{"Tap “Name”", "Type “ana”", "Tap “Password”", "Type a secret", "Tap “Sign in”", "See “Welcome, ana”"}
		if !slices.Equal(said(got.Steps), want) || got.Name != "Signing in" || got.Device != "Pixel" {
			t.Fatalf("%q %+v", said(got.Steps), got)
		}
		if pixel.word != "hunter2" || pixel.opened != 1 {
			t.Fatalf("the device had %+v", pixel)
		}
		if b := asJSON(first(s.tests.now())); bytes.Contains(b, []byte("hunter2")) {
			t.Errorf("the page is sent the password: %s", b)
		}
	})
}

func first(v any, _ <-chan struct{}) any { return v }

func TestATapTheDeviceHadAlreadyIsToldFromTheScreenBeforeIt(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		ok(t, testDo(t, s, "record", onPixel()))
		time.Sleep(10 * time.Second)
		userDoes(t, s, "U1", "input", `{"type":"touch","phase":"down","x":0.5,"y":0.13}`)
		userDoes(t, s, "U1", "input", `{"type":"touch","phase":"up","x":0.5,"y":0.13}`)
		// A screen read since is another one.
		time.Sleep(5 * time.Second)
		ok(t, testDo(t, s, "step", onPixel("step", Step{Do: "tap", X: .5, Y: .13}, "done", true, "ago", 5000)))
		if got := steps(s, "U1"); !slices.Equal(got, []string{"Tap “Shop”"}) || pixel.at != "sign" {
			t.Fatalf("%q at %s", got, pixel.at)
		}
		refused(t, testDo(t, s, "step", onPixel("step", Step{Do: "see", X: .5, Y: .9})), "nothing there to look for")
		refused(t, testDo(t, s, "record", onPixel()), "already being recorded")
		ok(t, testDo(t, s, "undo", onPixel()))
		refused(t, testDo(t, s, "save", onPixel()), "no steps yet")
		ok(t, testDo(t, s, "discard", onPixel()))
		refused(t, testDo(t, s, "undo", onPixel()), "No test is being recorded")
	})
}

func TestATestPassesAgainAndFailsWhenWhatItChecksIsGone(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		id := signIn(t, s)
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		refused(t, testDo(t, s, "record", onPixel()), `Signing in`)
		time.Sleep(2 * time.Second)
		refused(t, ask(s, "a", "device_press", home), `"Test: Signing in" is using this device`)
		if r := ended(s, "U1"); r.State != runPassed || r.Picture == "" || r.Step != 6 {
			t.Fatalf("%+v", r)
		}
		ok(t, ask(s, "a", "device_press", home))
		ok(t, ask(s, "a", "device_release", `{}`))
		pixel.greets = "Hi, "
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		if r := ended(s, "U1"); r.State != runFailed || r.Step != 6 || r.Doing != "See “Welcome, ana”" || !strings.Contains(r.Why, "“Welcome, ana” isn't on the screen") || r.Picture == "" {
			t.Fatalf("%+v", r)
		}
		if len(s.tests.runs) != 1 {
			t.Errorf("%d runs are kept", len(s.tests.runs))
		}
	})
}

func TestATestRecordedOnAndroidRunsOnALinkedIPhone(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, _, iphone := shops(t)
		id := signIn(t, s)
		list(t, s, true)
		time.Sleep(time.Second)
		ok(t, testDo(t, s, "run", map[string]any{"device": "mac~I1", "test": id}))
		if r := ended(s, "mac~I1"); r.State != runPassed {
			t.Fatalf("%+v", r)
		}
		if iphone.name != "ana" || iphone.word != "hunter2" || iphone.opened != 1 {
			t.Fatalf("%+v", iphone)
		}
	})
}

func TestARunWaitsForTheScreenTheStepBeforeLeftToGo(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		s.tests.list = []Test{{ID: "x", Name: "Again", App: "dev.shop", AppName: "Shop", Steps: []Step{
			{Do: "press", Text: "home"}, {Do: "tap", On: &Target{Type: "Icon", Label: "Shop", Frame: device.Rect{X: .1, Y: .1, W: .8, H: .06}}},
			{Do: "see", On: &Target{Type: "android.widget.Field", Label: "Name"}},
		}}}
		pixel.fades = 2 * time.Second
		ok(t, testDo(t, s, "run", onPixel("test", "x")))
		// A tap on the way back, still there, would leave the home screen.
		if r := ended(s, "U1"); r.State != runPassed || pixel.at != "sign" {
			t.Fatalf("%+v, at %s", r, pixel.at)
		}
	})
}

func TestARunOpensTheAppsTheRecordingUsedAnew(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		ok(t, testDo(t, s, "record", onPixel()))
		time.Sleep(5 * time.Second)
		ok(t, testDo(t, s, "step", onPixel("step", Step{Do: "tap", X: .5, Y: .13})))
		time.Sleep(5 * time.Second)
		ok(t, testDo(t, s, "step", onPixel("step", Step{Do: "see", X: .5, Y: .23})))
		ok(t, testDo(t, s, "save", onPixel("name", "Open")))
		test := s.tests.list[0]
		if !slices.Equal(test.Uses, []string{"dev.shop"}) || test.App != "" {
			t.Fatalf("%+v", test)
		}
		// Left signed in, the shop would come back there from its icon.
		pixel.mu.Lock()
		pixel.at, pixel.pid = "in", 7
		pixel.mu.Unlock()
		ok(t, testDo(t, s, "run", onPixel("test", test.ID)))
		if r := ended(s, "U1"); r.State != runPassed || pixel.at != "sign" {
			t.Fatalf("%+v, at %s", r, pixel.at)
		}
	})
}

func TestARunSaysTheAppCrashedAndWhere(t *testing.T) {
	for _, crashed := range []string{"", "reopens", "asks"} {
		t.Run(crashed, func(t *testing.T) {
			synctest.Test(t, func(t *testing.T) {
				s, pixel, _ := shops(t)
				pixel.crashed = crashed
				pixel.crashes = []device.Crash{{ID: "old", App: "dev.shop", What: "before"}}
				s.tests.list = []Test{{ID: "x", Name: "Paying", App: "dev.shop", AppName: "Shop", Steps: []Step{{Do: "tap", On: &Target{Label: "Explode"}}}}}
				ok(t, testDo(t, s, "run", onPixel("test", "x")))
				if r := ended(s, "U1"); r.State != runFailed || r.Why != "Shop crashed: boom\nPay.swift:7" {
					t.Fatalf("%+v", r)
				}
			})
		})
	}
}

func TestTheUserTakingTheDeviceOverStopsARun(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, _, _ := shops(t)
		id := signIn(t, s)
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		time.Sleep(5 * time.Second)
		userDoes(t, s, "U1", "use", `{"taken":true}`)
		if r := ended(s, "U1"); r.State != runStopped || r.Why == "" {
			t.Fatalf("%+v", r)
		}
		// The run is over, and the device stays the user's until they give it back.
		if u, _ := s.useNow("U1"); !u.Taken {
			t.Errorf("the device the user took is %+v", u)
		}
		userDoes(t, s, "U1", "use", `{"taken":false}`)
		if u, _ := s.useNow("U1"); u.Agent != nil {
			t.Errorf("the device is still %+v's", u.Agent)
		}
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		time.Sleep(3 * time.Second)
		ok(t, testDo(t, s, "stop", onPixel()))
		if r := ended(s, "U1"); r.State != runStopped || r.Why != "" {
			t.Fatalf("%+v", r)
		}
	})
}

func TestAChatThatClosesStopsTheTestsItRan(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, _, _ := shops(t)
		id := signIn(t, s)
		_, err := s.run(t.Context(), "U1", id, "", Agent{ID: "a", Title: "Chat a"})
		ok(t, err)
		ok(t, testDo(t, s, "run", map[string]any{"device": "mac~I1", "test": id}))
		time.Sleep(5 * time.Second)
		s.Closed("a")
		ended(s, "U1")
		s.tests.mu.Lock()
		chats := *s.tests.runs[slices.IndexFunc(s.tests.runs, func(r *Run) bool { return r.Device == "U1" })]
		s.tests.mu.Unlock()
		if chats.State != runStopped {
			t.Fatalf("the run of a chat that closed went on: %+v", chats)
		}
		if u, _ := s.useNow("U1"); u.Agent != nil {
			t.Errorf("the device is still %+v's", u.Agent)
		}
		// One the user started is theirs to stop.
		s.tests.mu.Lock()
		users := s.tests.going("mac~I1")
		s.tests.mu.Unlock()
		if users == nil {
			t.Fatal("the user's own run was stopped with the chat's")
		}
		ok(t, testDo(t, s, "stop", map[string]any{"device": "mac~I1"}))
		ended(s, "mac~I1")
	})
}

func TestAFingerComesUpWhenItsStepIsStoppedHalfway(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, iphone := shops(t)
		list(t, s, true)
		for id, on := range map[string]*shop{"U1": pixel, "mac~I1": iphone} {
			ctx, stop := context.WithCancel(t.Context())
			done := make(chan error, 1)
			go func() { done <- s.byHand(ctx, id, Step{Do: "swipe", X: .5, Y: .8, X2: .5, Y2: .2, MS: 3000}) }()
			time.Sleep(time.Second)
			on.mu.Lock()
			down := on.touching
			on.mu.Unlock()
			stop()
			if err := <-done; err == nil || !down {
				t.Fatalf("%s: stopped halfway with the finger down (%v), the swipe said %v", id, down, err)
			}
			on.mu.Lock()
			still := on.touching
			on.mu.Unlock()
			if still {
				t.Errorf("%s: the finger was left down", id)
			}
		}
	})
}

func TestARunSaysAnAppCrashedThatItOpenedFromTheHomeScreenOrThatTheDeviceDoesNotList(t *testing.T) {
	explode := Step{Do: "tap", On: &Target{Label: "Explode"}}
	icon := Step{Do: "tap", On: &Target{Type: "Icon", Label: "Shop", Frame: device.Rect{X: .1, Y: .1, W: .8, H: .06}}}
	for why, c := range map[string]struct {
		test     Test
		unlisted bool
		want     string
	}{
		"from the home screen": {Test{ID: "x", Name: "Paying", Uses: []string{"dev.shop"}, Steps: []Step{icon, explode}}, false, "Shop crashed: boom\nPay.swift:7"},
		"not listed":           {Test{ID: "x", Name: "Paying", App: "dev.shop", AppName: "Shop", Steps: []Step{explode}}, true, "Shop crashed: boom\nPay.swift:7"},
		"another app's crash":  {Test{ID: "x", Name: "Paying", Uses: []string{"dev.other"}, Steps: []Step{icon, explode}}, false, ""},
	} {
		t.Run(why, func(t *testing.T) {
			synctest.Test(t, func(t *testing.T) {
				s, pixel, _ := shops(t)
				pixel.unlisted = c.unlisted
				pixel.crashes = []device.Crash{{ID: "old", App: "dev.shop", What: "before"}}
				s.tests.list = []Test{c.test}
				ok(t, testDo(t, s, "run", onPixel("test", "x")))
				r := ended(s, "U1")
				if c.want == "" && r.State != runPassed || c.want != "" && (r.State != runFailed || r.Why != c.want) {
					t.Fatalf("%+v", r)
				}
			})
		})
	}
}

func TestARunLooksAboveForWhatAScreenLeftScrolledHides(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		pixel.lazy = true
		s.tests.list = []Test{{ID: "x", Name: "Up", App: "dev.shop", AppName: "Shop", Steps: []Step{
			{Do: "swipe", X: .5, Y: .8, X2: .5, Y2: .2, MS: 300}, {Do: "see", On: &Target{Type: "android.widget.Field", Label: "Name"}},
		}}}
		ok(t, testDo(t, s, "run", onPixel("test", "x")))
		if r := ended(s, "U1"); r.State != runPassed {
			t.Fatalf("%+v, scrolled %v", r, pixel.scrolled)
		}
	})
}

func TestTypingInAFieldThatSaysOnlyThatItHidesItIsToldToNoOne(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		pixel.pin = true
		ok(t, testDo(t, s, "record", onPixel("app", "dev.shop", "appName", "Shop")))
		for _, st := range []Step{{Do: "tap", X: .5, Y: .23}, {Do: "type", Text: "ana"}, {Do: "tap", X: .5, Y: .33}, {Do: "type", Text: "4821"}, {Do: "tap", X: .5, Y: .53}} {
			ok(t, testDo(t, s, "step", onPixel("step", st)))
		}
		want := []string{"Tap “Name”", "Type “ana”", "Tap 50%, 33%", "Type a secret", "Tap “Sign in”"}
		if got := steps(s, "U1"); !slices.Equal(got, want) || pixel.word != "4821" {
			t.Fatalf("%q, and the device had %q", got, pixel.word)
		}
		if b := asJSON(first(s.tests.now())); bytes.Contains(b, []byte("4821")) {
			t.Errorf("the page is sent the PIN: %s", b)
		}
		ok(t, testDo(t, s, "discard", onPixel()))
	})
}

func TestTheUserRunsATestOnADeviceAnAgentHasOnceTheyTookItOver(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, _, _ := shops(t)
		id := signIn(t, s)
		ok(t, ask(s, "a", "device_press", home))
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		if r := ended(s, "U1"); r.State != runStopped || !strings.Contains(r.Why, "Take it over first") {
			t.Fatalf("%+v", r)
		}
		userDoes(t, s, "U1", "use", `{"taken":true}`)
		ok(t, testDo(t, s, "run", onPixel("test", id)))
		if r := ended(s, "U1"); r.State != runPassed {
			t.Fatalf("%+v", r)
		}
		refused(t, ask(s, "a", "device_press", home), "took this device over")
		userDoes(t, s, "U1", "use", `{"taken":false}`)
		refused(t, ask(s, "a", "device_press", home), "Look at it")
		ok(t, ask(s, "a", "device_ui", `{}`))
		ok(t, ask(s, "a", "device_press", home))
	})
}

func tell(s *Service, agent, tool, args string) (map[string]any, error) {
	list := s.Tools()
	i := slices.IndexFunc(list, func(m mcp.Tool) bool { return m.Name == tool })
	out, err := list[i].Run(context.Background(), &mcp.Call{Host: &agentHost{}, Args: json.RawMessage(args), Caller: proto.AgentSummary{ID: agent, Title: "Chat " + agent}})
	var v map[string]any
	json.Unmarshal(asJSON(out), &v)
	return v, err
}

func TestAnAgentRecordsATestAndHearsHowItsRunWent(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		ok(t, ask(s, "a", "device_test_record", `{"device":"U1","action":"start","app":"dev.shop"}`))
		// Looking is no step.
		ok(t, ask(s, "a", "device_ui", `{"device":"U1"}`))
		ok(t, ask(s, "a", "device_tap", `{"device":"U1","label":"password"}`))
		ok(t, ask(s, "a", "device_type", `{"text":"hunter2"}`))
		ok(t, ask(s, "a", "device_tap", `{"device":"U1","x":0.5,"y":0.53}`))
		ok(t, ask(s, "a", "device_test_record", `{"device":"U1","action":"check","text":"Welcome, "}`))
		saved, err := tell(s, "a", "device_test_record", `{"device":"U1","action":"save","name":"In"}`)
		ok(t, err)
		if got := string(asJSON(saved["steps"])); got != `["Tap “Password”","Type a secret","Tap “Sign in”","See “Welcome,”"]` {
			t.Fatalf("%s", got)
		}
		again := `{"device":"U1","test":"` + saved["test"].(string) + `"}`
		pixel.signs = 15 * time.Second
		s.tests.list[0].Steps = append(s.tests.list[0].Steps, slices.Repeat([]Step{{Do: "swipe", X: .5, Y: .3, X2: .5, Y2: .31, MS: 5000}}, 8)...)
		out, err := tell(s, "a", "device_test_run", again)
		ok(t, err)
		if out["result"] != runGoing {
			t.Fatalf("%v", out)
		}
		time.Sleep(time.Minute)
		if out, _ = tell(s, "a", "device_test_run", again); out["result"] != runPassed || out["screenshot"] == "" || pixel.opened != 2 {
			t.Fatalf("%v after %d", out, pixel.opened)
		}
		ok(t, ask(s, "a", "device_test_record", `{"device":"U1","action":"start"}`))
		s.Closed("a")
		if steps(s, "U1") != nil || len(s.tests.recs) != 0 {
			t.Error("a closed chat goes on recording")
		}
	})
}

func TestADeviceTurnedOffIsNotTurnedOnByItsRecording(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		s, pixel, _ := shops(t)
		ok(t, testDo(t, s, "record", onPixel("app", "dev.shop")))
		ok(t, testDo(t, s, "step", onPixel("step", Step{Do: "tap", X: .5, Y: .23})))
		pixel.mu.Lock()
		pixel.info.Booted = false
		pixel.mu.Unlock()
		time.Sleep(time.Minute)
		if b := asJSON(first(s.tests.now())); !bytes.Contains(b, []byte(`"off":true`)) || pixel.woken != 1 {
			t.Fatalf("%s, asked %d times since", b, pixel.woken)
		}
		ok(t, testDo(t, s, "save", onPixel()))
	})
}

func TestTestsOutlivePocketdAndAreOnlyOnTheOwnersPage(t *testing.T) {
	db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
	s, _ := desk(t)
	ok(t, s.Keep(db))
	s.tests.mu.Lock()
	ok(t, s.tests.put(Test{ID: "b", Name: "Later", At: 2, Steps: []Step{{Do: "press", Text: "home"}}}))
	ok(t, s.tests.put(Test{ID: "a", Name: "Earlier", At: 1}))
	s.tests.mu.Unlock()
	again, _ := desk(t)
	ok(t, again.Keep(db))
	if l := again.tests.list; len(l) != 2 || l[0].Name != "Earlier" || l[1].Steps[0].Text != "home" {
		t.Fatalf("%+v", l)
	}
	send(again, http.MethodDelete, "api/tests/a", nil)
	last, _ := desk(t)
	ok(t, last.Keep(db))
	if l := last.tests.list; len(l) != 1 || l[0].ID != "b" {
		t.Fatalf("%+v", l)
	}
	w := httptest.NewRecorder()
	last.ServeHTTP(w, httptest.NewRequest(http.MethodGet, last.Path(false)+"api/tests", nil))
	if w.Code == http.StatusOK {
		t.Error("a peer that only drives reads the tests")
	}
}
