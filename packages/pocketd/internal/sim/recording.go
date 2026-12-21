package sim

import (
	"bytes"
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/live"
)

var (
	errRecording   = errors.New("A test is already being recorded on this device")
	errNoRecording = errors.New("No test is being recorded on this device")
)

// settle is how long a screen has to change after something was done to it, before it is read.
const settle = 600 * time.Millisecond

// recording is a test being made on a device. Its screen is read all the while, since what a tap was on can't be told
// once the tap has changed it, and an Android device takes a second to say.
type recording struct {
	Test
	// device is its id, and by the agent that records, none for the user.
	device string
	by     Agent
	taken  int
	// acted is when the last thing was done to the device.
	acted time.Time
	// before and last are the screen as it was read the last two times.
	before, last reading
	// off is the device being off, which ends the reading and leaves the steps to be saved.
	off bool
	// fronted is the act after which the app in front was last asked for.
	fronted time.Time
	wake    chan struct{}
	stop    context.CancelFunc
	// turn has steps done in the order they came.
	turn sync.Mutex
}

type reading struct {
	began, ended time.Time
	els          []device.Element
}

func (r *recording) ready() bool { return !r.off && r.last.began.After(r.acted.Add(settle)) }

// as is the screen as it was at t.
func (r *recording) as(t time.Time) []device.Element {
	if r.last.ended.After(t) && !r.before.ended.IsZero() {
		return r.before.els
	}
	return r.last.els
}

// told is an answer of the page's, kept to be read here.
type told struct {
	header http.Header
	code   int
	body   bytes.Buffer
}

func (t *told) Header() http.Header         { return t.header }
func (t *told) Write(b []byte) (int, error) { return t.body.Write(b) }
func (t *told) WriteHeader(code int)        { t.code = code }

// onPage does what the page would with a device, here or on a linked machine.
func (s *Service) onPage(ctx context.Context, id, method, route string, body, out any) error {
	var b []byte
	if body != nil {
		var err error
		if b, err = json.Marshal(body); err != nil {
			return err
		}
	}
	machine, local := s.place(id)
	at := "api/devices/" + url.PathEscape(local) + "/" + route
	if machine != "" {
		return s.call(ctx, machine, method, at, bytes.NewReader(b), out)
	}
	req, err := http.NewRequestWithContext(ctx, method, "http://devices/"+at, bytes.NewReader(b))
	if err != nil {
		return err
	}
	t := &told{header: http.Header{}, code: http.StatusOK}
	s.page.ServeHTTP(t, req)
	if t.code != http.StatusOK {
		var v struct{ Error string }
		json.Unmarshal(t.body.Bytes(), &v)
		return errors.New(cmp.Or(v.Error, http.StatusText(t.code)))
	}
	return json.Unmarshal(t.body.Bytes(), out)
}

func (s *Service) elements(ctx context.Context, id string) ([]device.Element, error) {
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	var els []device.Element
	return els, s.onPage(ctx, id, http.MethodGet, "ui", nil, &els)
}

// listed is every device of this machine and of those linked to it.
func (s *Service) listed(ctx context.Context) []placed {
	here, _ := s.here(ctx)
	_, there := s.elsewhere(ctx, pageWait)
	return append(here, there...)
}

// about is what the list says of device id. One it doesn't list is off.
func (s *Service) about(ctx context.Context, id string) placed {
	list := s.listed(ctx)
	if i := slices.IndexFunc(list, func(d placed) bool { return d.ID == id }); i >= 0 {
		return list[i]
	}
	return placed{Info: device.Info{ID: id, Name: id}}
}

// record starts a test on device id. The app starts over, or the home screen comes up for none, so that a run can start
// where the recording did. by is the agent that asked, which does it as it does all else to a device, so not while the
// user has it.
func (s *Service) record(ctx context.Context, id, app, appName string, by Agent) error {
	k := &s.tests
	k.mu.Lock()
	if _, ok := k.recs[id]; ok {
		k.mu.Unlock()
		return errRecording
	}
	if r := k.going(id); r != nil {
		// What the run does would be recorded as the new test's steps.
		k.mu.Unlock()
		return fmt.Errorf("%q is running on this device", r.Name)
	}
	// Held from here, or two that start at once would each take the other's steps.
	k.recs[id] = nil
	k.mu.Unlock()
	err := s.openAnew(ctx, id, app, by)
	about := s.about(ctx, id)
	k.mu.Lock()
	defer k.mu.Unlock()
	if err != nil {
		delete(k.recs, id)
		return err
	}
	ctx, stop := context.WithCancel(context.Background())
	// An app takes longer to come up than to change its screen.
	r := &recording{Test: Test{App: app, AppName: appName, Device: about.Name, Steps: []Step{}}, device: id, by: by, acted: time.Now().Add(settle), wake: make(chan struct{}, 1), stop: stop}
	k.recs[id] = r
	k.tell()
	go s.follow(ctx, r)
	return nil
}

// openAnew starts app over, or shows the home screen for none.
func (s *Service) openAnew(ctx context.Context, id, app string, by Agent) error {
	if by.ID != "" {
		tool, args := "device_press", map[string]any{"button": "home"}
		if app != "" {
			tool, args = "device_open_app", map[string]any{"app": app, "restart": true}
		}
		_, err := s.act(ctx, by, "", tool, id, args)
		return err
	}
	var ok any
	if app == "" {
		return s.input(ctx, id, live.ClientMessage{Type: "press", Button: "home"})
	}
	at := "apps/" + url.PathEscape(app) + "/"
	if err := s.onPage(ctx, id, http.MethodPost, at+"terminate", nil, &ok); err != nil {
		return err
	}
	return s.onPage(ctx, id, http.MethodPost, at+"launch", nil, &ok)
}

// follow reads the screen of r's device until ctx ends or the device is off.
func (s *Service) follow(ctx context.Context, r *recording) {
	k := &s.tests
	for failed := 0; ctx.Err() == nil; {
		k.mu.Lock()
		at := time.Until(r.acted.Add(settle))
		k.mu.Unlock()
		if pause(ctx, at) != nil {
			return
		}
		began := time.Now()
		els, err := s.elements(ctx, r.device)
		if err != nil {
			// Reading one that was turned off would turn it on again.
			if failed++; !s.about(ctx, r.device).Booted || failed > 5 {
				k.mu.Lock()
				r.off = true
				k.tell()
				k.mu.Unlock()
				return
			}
		}
		k.mu.Lock()
		was, since := r.ready(), time.Since(r.acted)
		if err == nil {
			failed, r.before, r.last = 0, r.last, reading{began, time.Now(), els}
		}
		if r.ready() != was {
			k.tell()
		}
		acted := r.acted
		ask := r.ready() && !r.fronted.Equal(acted)
		k.mu.Unlock()
		if ask {
			s.front(ctx, r, acted)
		}
		// The longer nothing was done, the less there is to see.
		select {
		case <-r.wake:
		case <-time.After(min(5*time.Second, max(time.Second, since/6))):
		case <-ctx.Done():
		}
	}
}

// front adds the app in front of r's device, once what was done at acted has come up, to the apps r uses. A device
// that can't tell is left at what its screen shows.
func (s *Service) front(ctx context.Context, r *recording, acted time.Time) {
	out, err := s.act(ctx, r.by, "", "device_app", r.device, nil)
	var v struct{ App device.App }
	if b, _ := json.Marshal(out); err == nil {
		err = json.Unmarshal(b, &v)
	}
	k := &s.tests
	k.mu.Lock()
	defer k.mu.Unlock()
	r.fronted = acted
	if id := v.App.ID; err == nil && id != "" && !v.App.Home && id != r.App && !slices.Contains(r.Uses, id) {
		r.Uses = append(r.Uses, id)
	}
}

// pause waits for d, or returns early with ctx's error.
func pause(ctx context.Context, d time.Duration) error {
	select {
	case <-time.After(d):
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

func (k *tests) recording(id string) (*recording, error) {
	k.mu.Lock()
	defer k.mu.Unlock()
	if r := k.recs[id]; r != nil {
		return r, nil
	}
	return nil, errNoRecording
}

// known waits for r's screen to be known as it is now. Past ctx's end, or once the device is off, it is as last read.
func (k *tests) known(ctx context.Context, r *recording) []device.Element {
	for {
		k.mu.Lock()
		ready, els, news := r.ready() || r.off, r.last.els, k.news
		k.mu.Unlock()
		if ready {
			return els
		}
		select {
		case <-news:
		case <-ctx.Done():
			return els
		}
	}
}

// knownWait is how long a step waits for the screen it is on to be read.
const knownWait = 15 * time.Second

// step adds what the user did to the test being recorded on device id, and does it unless the device had it already, at
// at. It answers how many steps the test has taken.
func (s *Service) step(ctx context.Context, id string, st Step, did bool, at time.Time) (int, error) {
	if err := st.whole(); err != nil {
		return 0, err
	}
	k := &s.tests
	r, err := k.recording(id)
	if err != nil {
		return 0, err
	}
	r.turn.Lock()
	defer r.turn.Unlock()
	st.On, st.Secret = nil, false
	if st.Do == "tap" || st.Do == "hold" || st.Do == "see" {
		var els []device.Element
		if did {
			k.mu.Lock()
			els = r.as(at)
			k.mu.Unlock()
		} else {
			wait, stop := context.WithTimeout(ctx, knownWait)
			els = k.known(wait, r)
			stop()
		}
		st.On, st.Secret = under(els, st.X, st.Y), st.Do == "tap" && hides(els, st.X, st.Y)
		if st.Do == "see" && st.On == nil {
			return 0, errors.New("There's nothing there to look for. Click a text or a button")
		}
	}
	if !did && st.Do != "see" {
		if err := s.byHand(ctx, id, st); err != nil {
			return 0, err
		}
	}
	return k.took(r, st), nil
}

// took adds a step that was done to r, if it is still being recorded, and says how many it has taken.
func (k *tests) took(r *recording, st Step) int {
	k.mu.Lock()
	defer k.mu.Unlock()
	if k.recs[r.device] != r {
		return r.taken
	}
	r.Steps = add(r.Steps, st)
	r.taken++
	if st.Do != "see" {
		r.acted = time.Now()
		select {
		case r.wake <- struct{}{}:
		default:
		}
	}
	k.tell()
	return r.taken
}

// input sends the device what a finger or a key of the user's does.
func (s *Service) input(ctx context.Context, id string, m live.ClientMessage) error {
	var ok any
	return s.onPage(ctx, id, http.MethodPost, "input", m, &ok)
}

// byHand does a step as the user would.
func (s *Service) byHand(ctx context.Context, id string, st Step) error {
	switch st.Do {
	case "type":
		return s.input(ctx, id, live.ClientMessage{Type: "type", Text: st.Text})
	case "press":
		return s.input(ctx, id, live.ClientMessage{Type: "press", Button: st.Text})
	case "rotate":
		return s.input(ctx, id, live.ClientMessage{Type: "rotate", Orientation: st.Text})
	case "key":
		var err error
		for _, code := range st.Keys {
			err = errors.Join(err, s.input(ctx, id, live.ClientMessage{Type: "key", Code: code, Down: true}))
		}
		for _, code := range slices.Backward(st.Keys) {
			err = errors.Join(err, s.input(ctx, id, live.ClientMessage{Type: "key", Code: code}))
		}
		return err
	case "tap", "hold", "swipe":
		took, moves := st.took(), 0
		if st.Do == "swipe" {
			moves = max(2, int(took/(16*time.Millisecond)))
		} else {
			st.X2, st.Y2 = st.X, st.Y
		}
		touch := func(ctx context.Context, phase string, f float64) error {
			return s.input(ctx, id, live.ClientMessage{Type: "touch", Phase: phase, X: st.X + (st.X2-st.X)*f, Y: st.Y + (st.Y2-st.Y)*f})
		}
		err := touch(ctx, "down", 0)
		began := time.Now()
		for i := 1; i <= moves && err == nil; i++ {
			f := float64(i) / float64(moves)
			if err = pause(ctx, time.Until(began.Add(time.Duration(f*float64(took))))); err == nil {
				err = touch(ctx, "move", f)
			}
		}
		if moves == 0 {
			err = errors.Join(err, pause(ctx, took))
		}
		// A step stopped halfway, as by Take over, still lifts the finger: one left down holds the screen for good.
		lift, done := context.WithTimeout(context.WithoutCancel(ctx), liftWithin)
		defer done()
		return errors.Join(err, touch(lift, "up", 1))
	}
	return errors.New("Not something a finger does")
}

// liftWithin is how long a finger has to come up once its step has ended or was stopped.
const liftWithin = 5 * time.Second

// took is how long the finger of a step stays down.
func (st Step) took() time.Duration {
	ms, least := st.MS, 50
	switch {
	case st.Do == "hold":
		ms, least = cmp.Or(ms, 800), 600
	case st.Do == "swipe":
		ms, least = cmp.Or(ms, 300), 80
	default:
		ms = 50
	}
	return time.Duration(min(5000, max(least, ms))) * time.Millisecond
}

// check waits for text to show on the device, and adds that to the test being recorded there.
func (s *Service) check(ctx context.Context, by Agent, id, text string) error {
	r, err := s.tests.recording(id)
	if err != nil {
		return err
	}
	t := Target{Label: strings.TrimSpace(text)}
	e, err := s.seek(ctx, by, id, t, nil)
	if err != nil {
		return err
	}
	s.tests.took(r, Step{Do: "see", On: targetOf(e)})
	return nil
}

func (k *tests) undo(id string) error {
	r, err := k.recording(id)
	if err != nil {
		return err
	}
	k.mu.Lock()
	defer k.mu.Unlock()
	if n := len(r.Steps); n > 0 {
		r.Steps = slices.Clone(r.Steps[:n-1])
		k.tell()
	}
	return nil
}

// save ends the recording on device id as a test called name.
func (k *tests) save(id, name string) (Test, error) {
	r, err := k.recording(id)
	if err != nil {
		return Test{}, err
	}
	k.mu.Lock()
	defer k.mu.Unlock()
	if len(r.Steps) == 0 {
		return Test{}, errors.New("The test has no steps yet")
	}
	t := r.Test
	t.ID, t.Name, t.At = secret()[:8], cmp.Or(strings.TrimSpace(name), fmt.Sprintf("Test %d", len(k.list)+1)), time.Now().UnixMilli()
	if err := k.put(t); err != nil {
		return Test{}, err
	}
	k.end(r)
	return t, nil
}

// end ends r. k.mu is held.
func (k *tests) end(r *recording) {
	r.stop()
	if k.recs[r.device] == r {
		delete(k.recs, r.device)
	}
	k.tell()
}

// discard ends the recording on device id with no test.
func (k *tests) discard(id string) {
	k.mu.Lock()
	defer k.mu.Unlock()
	if r := k.recs[id]; r != nil {
		k.end(r)
	}
}

// left ends what an agent whose chat closed was recording, and the tests it had running: no one is left to ask how
// they went.
func (k *tests) left(agent string) {
	k.mu.Lock()
	defer k.mu.Unlock()
	for _, r := range k.recs {
		if r != nil && r.by.ID == agent {
			k.end(r)
		}
	}
	for _, r := range k.runs {
		if agent != "" && r.by.ID == agent && r.State == runGoing {
			r.stop()
		}
	}
}

// watched is the recording an agent's call on device id goes into, and the screen the call is made on. A call that
// names no device is on the only one that runs here.
func (s *Service) watched(ctx context.Context, id string) (*recording, []device.Element) {
	k := &s.tests
	k.mu.Lock()
	r := k.recs[id]
	if id == "" {
		for at, rec := range k.recs {
			if machine, _ := s.place(at); machine == "" {
				r = rec
			}
		}
	}
	k.mu.Unlock()
	if r == nil {
		return nil, nil
	}
	ctx, stop := context.WithTimeout(ctx, knownWait)
	defer stop()
	return r, k.known(ctx, r)
}
