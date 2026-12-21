package sim

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"slices"
	"strings"
	"time"

	"github.com/mingo023/zoes-device/device"
)

// How a run stands.
const (
	runGoing   = "running"
	runPassed  = "passed"
	runFailed  = "failed"
	runStopped = "stopped"
)

// Run is a test done again on a device.
type Run struct {
	Device string `json:"device"`
	Test   string `json:"test"`
	Name   string `json:"name"`
	State  string `json:"state"`
	// Step is the one it is at, or stopped at, of Of; 0 is opening the app. Doing is that step in words.
	Step  int    `json:"step"`
	Of    int    `json:"of"`
	Doing string `json:"doing,omitempty"`
	Why   string `json:"why,omitempty"`
	// Picture is the screen the run ended on.
	Picture string `json:"picture,omitempty"`
	At      int64  `json:"at"`
	MS      int64  `json:"ms,omitempty"`

	by   Agent
	stop context.CancelFunc
	done chan struct{}
	// owed is its agent having been told only that it goes on.
	owed bool
}

// drop removes the picture of a run no longer shown.
func (r *Run) drop() {
	if r.Picture != "" {
		os.Remove(r.Picture)
	}
}

const (
	// seekWait is how long a step waits for its thing to show, as while a screen loads. After seekStill without it the
	// screen is scrolled for it: a smaller one shows less at once.
	seekWait, seekStill = 20 * time.Second, 4 * time.Second
	// owedFor is how long an agent has to ask how a run went. Past it, it asks for another.
	owedFor = 3 * time.Minute
	// reportWait is how long a run waits for the report of an app that died, which a Mac takes a while to write.
	reportWait = 45 * time.Second
)

// going is the run on device id that hasn't ended. k.mu is held.
func (k *tests) going(id string) *Run {
	if i := slices.IndexFunc(k.runs, func(r *Run) bool { return r.Device == id && r.State == runGoing }); i >= 0 {
		return k.runs[i]
	}
	return nil
}

// run starts test on device id. by is the agent that asked, which has the device as with any act, and none is the user,
// for whom Zoes takes it like an agent would: the page shows it, and Take over stops it. app is the test's app where the
// device has it under another id.
func (s *Service) run(ctx context.Context, id, test, app string, by Agent) (*Run, error) {
	about := s.about(ctx, id)
	k := &s.tests
	k.mu.Lock()
	defer k.mu.Unlock()
	if i := slices.IndexFunc(k.runs, func(r *Run) bool { return r.Device == id && r.Test == test && r.by.ID == by.ID && r.owed }); i >= 0 {
		r := k.runs[i]
		if r.State == runGoing {
			return r, nil
		}
		if r.owed = false; time.Since(time.UnixMilli(r.At+r.MS)) < owedFor {
			return r, nil
		}
	}
	i := slices.IndexFunc(k.list, func(t Test) bool { return t.ID == test })
	if i < 0 {
		return nil, errors.New("There is no such test. device_tests lists them with their ids.")
	}
	if _, ok := k.recs[id]; ok {
		return nil, errRecording
	}
	if r := k.going(id); r != nil {
		return nil, fmt.Errorf("%q is running on this device", r.Name)
	}
	t := k.list[i]
	ctx, stop := context.WithCancel(context.Background())
	r := &Run{Device: id, Test: t.ID, Name: t.Name, State: runGoing, Of: len(t.Steps), At: time.Now().UnixMilli(), by: by, stop: stop, done: make(chan struct{})}
	k.runs = slices.DeleteFunc(k.runs, func(o *Run) bool {
		old := o.Device == id && o.Test == t.ID
		if old {
			o.drop()
		}
		return old
	})
	k.runs = append(k.runs, r)
	k.tell()
	go func() {
		defer close(r.done)
		defer stop()
		p := &player{s: s, r: r, t: t, who: by, app: app, platform: about.Platform}
		if by.ID == "" {
			p.who = Agent{ID: "test-" + secret()[:8], Title: "Test: " + t.Name, Test: true}
			defer s.letGo(p.who.ID, id)
		}
		err := p.play(ctx)
		picture := p.picture(ctx, err)
		k.mu.Lock()
		defer k.mu.Unlock()
		r.MS, r.Picture = time.Now().UnixMilli()-r.At, picture
		switch {
		case err == nil:
			r.State, r.Step, r.Doing = runPassed, r.Of, ""
		case ctx.Err() != nil:
			r.State = runStopped
		case used(err):
			r.State, r.Why = runStopped, "The device was used while the test ran"
		case by.ID == "" && strings.Contains(err.Error(), "is using this device"):
			r.State, r.Why = runStopped, "An agent is using this device. Take it over first"
		default:
			r.State, r.Why = runFailed, err.Error()
		}
		k.tell()
	}()
	return r, nil
}

// used is whether err is the user having stepped in. A linked machine's comes as text.
func used(err error) bool {
	return err.Error() == errTaken.Error() || err.Error() == errStepped.Error()
}

// letGo ends who's use of the machine of device id. One gone silent keeps nothing waiting.
func (s *Service) letGo(who, id string) {
	machine, _ := s.place(id)
	if machine == "" {
		s.release(who, "")
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), s.listWait)
	defer cancel()
	s.releaseThere(ctx, machine, who, "")
}

func (k *tests) stopRun(id string) {
	k.mu.Lock()
	defer k.mu.Unlock()
	if r := k.going(id); r != nil {
		r.stop()
	}
}

// wait waits for r to end, as long as ctx does, and says how it stands.
func (k *tests) wait(ctx context.Context, r *Run) Run {
	select {
	case <-r.done:
	case <-ctx.Done():
	}
	k.mu.Lock()
	defer k.mu.Unlock()
	r.owed = r.State == runGoing
	return *r
}

// player does a test's steps as who.
type player struct {
	s        *Service
	r        *Run
	t        Test
	who      Agent
	app      string
	platform device.Platform
	// crashes is those the device knew of before the run, and pid the app's process as it was opened.
	crashes map[string]bool
	pid     int
}

func (p *player) at(step int, doing string) {
	k := &p.s.tests
	k.mu.Lock()
	defer k.mu.Unlock()
	p.r.Step, p.r.Doing = step, doing
	k.tell()
}

func (p *player) act(ctx context.Context, says, tool string, args map[string]any) error {
	_, err := p.s.act(ctx, p.who, says, tool, p.r.Device, args)
	return err
}

func (p *player) play(ctx context.Context) error {
	for _, c := range p.reports(ctx) {
		p.crashes[c.ID] = true
	}
	if err := p.begin(ctx); err != nil {
		return err
	}
	for i, st := range p.t.Steps {
		p.at(i+1, st.Say)
		if err := p.do(ctx, st); err != nil {
			return err
		}
	}
	// The app may still die of the last step.
	if err := pause(ctx, 2*settle); err != nil {
		return err
	}
	return p.alive(ctx)
}

// begin puts the device where the recording started.
func (p *player) begin(ctx context.Context) error {
	for _, app := range p.t.Uses {
		// One the device doesn't have, as on the other platform, or that isn't open, has nothing to close.
		if err := p.act(ctx, "Closing "+app, "device_close_app", map[string]any{"app": app}); err != nil && (used(err) || ctx.Err() != nil) {
			return err
		}
	}
	if p.t.App == "" {
		return p.act(ctx, "Going to the home screen", "device_press", map[string]any{"button": "home"})
	}
	name := cmp.Or(p.t.AppName, p.t.App)
	p.at(0, "Open "+name)
	if p.app == "" {
		p.app = p.t.App
		// The same app may go by another id on the other platform.
		apps := p.apps(ctx)
		if !slices.ContainsFunc(apps, func(a device.App) bool { return a.ID == p.app }) {
			if i := slices.IndexFunc(apps, func(a device.App) bool { return p.t.AppName != "" && strings.EqualFold(a.Name, p.t.AppName) }); i >= 0 {
				p.app = apps[i].ID
			}
		}
	}
	if err := p.act(ctx, "Opening "+name, "device_open_app", map[string]any{"app": p.app, "restart": true}); err != nil {
		if used(err) || ctx.Err() != nil {
			return err
		}
		return fmt.Errorf("Couldn't open %s there: %w", name, err)
	}
	if err := pause(ctx, 2*settle); err != nil {
		return err
	}
	p.pid, _ = p.process(ctx)
	return nil
}

func (p *player) apps(ctx context.Context) []device.App {
	var apps []device.App
	p.s.onPage(ctx, p.r.Device, http.MethodGet, "apps", nil, &apps)
	return apps
}

func (p *player) reports(ctx context.Context) []device.Crash {
	var all []device.Crash
	if p.crashes == nil {
		p.crashes = map[string]bool{}
	}
	p.s.onPage(ctx, p.r.Device, http.MethodGet, "crashes", nil, &all)
	return all
}

// process is the app's process now, 0 for none. A device doesn't list the apps it came with.
func (p *player) process(ctx context.Context) (pid int, listed bool) {
	apps := p.apps(ctx)
	if i := slices.IndexFunc(apps, func(a device.App) bool { return a.ID == p.app }); p.app != "" && i >= 0 {
		return apps[i].PID, true
	}
	return 0, false
}

// alive fails once the app has died, with why, which may take a while to come. Android may have opened it again by then,
// as another process, or keep the one that crashed until its "keeps stopping" is answered.
func (p *player) alive(ctx context.Context) error {
	pid, listed := p.process(ctx)
	same := pid != 0 && pid == p.pid
	if !listed {
		// No process tells of an app the device doesn't list, nor of those a test that starts at the home screen
		// opens: a report that came since the run began is all there is to go by.
		return cmp.Or(p.crashed(ctx), ctx.Err())
	}
	if same && p.platform != device.Android {
		return ctx.Err()
	}
	wait := reportWait
	if p.platform == device.Android {
		wait = 5 * time.Second
	}
	for began := time.Now(); ; {
		if err := p.crashed(ctx); err != nil {
			return err
		}
		if same {
			return ctx.Err()
		}
		if time.Since(began) > wait {
			if pid != 0 {
				// It ended by itself and was opened again, as a test's step may do.
				p.pid = pid
				return nil
			}
			return fmt.Errorf("%s closed", cmp.Or(p.t.AppName, p.app))
		}
		if err := pause(ctx, 2*time.Second); err != nil {
			return err
		}
	}
}

// crashed is the report, come since the run began, of one of the test's apps having died.
func (p *player) crashed(ctx context.Context) error {
	for _, c := range p.reports(ctx) {
		if p.crashes[c.ID] || c.App == "" || c.App != p.app && !slices.Contains(p.t.Uses, c.App) {
			continue
		}
		name := c.App
		if c.App == p.app {
			name = cmp.Or(p.t.AppName, p.app)
		} else if apps := p.apps(ctx); slices.ContainsFunc(apps, func(a device.App) bool { return a.ID == c.App && a.Name != "" }) {
			name = apps[slices.IndexFunc(apps, func(a device.App) bool { return a.ID == c.App })].Name
		}
		return fmt.Errorf("%s crashed: %s", name, strings.TrimSpace(c.What+"\n"+c.Where))
	}
	return nil
}

func (p *player) do(ctx context.Context, st Step) error {
	// What the step before did has to come up: until it does, the screen may still show what it left, as the
	// back button called “Settings” over the home screen's Settings.
	if err := pause(ctx, settle); err != nil {
		return err
	}
	x, y := st.X, st.Y
	if st.On != nil && st.Do != "type" {
		e, err := p.s.seek(ctx, p.who, p.r.Device, *st.On, p.alive)
		if err != nil || st.Do == "see" {
			return err
		}
		x, y = st.place(e)
	}
	switch st.Do {
	case "tap":
		return p.act(ctx, st.Say, "device_tap", map[string]any{"x": x, "y": y})
	case "hold":
		return p.act(ctx, st.Say, "device_swipe", map[string]any{"from_x": x, "from_y": y, "to_x": x, "to_y": y, "duration_ms": st.took().Milliseconds()})
	case "swipe":
		return p.act(ctx, st.Say, "device_swipe", map[string]any{"from_x": st.X, "from_y": st.Y, "to_x": st.X2, "to_y": st.Y2, "duration_ms": st.took().Milliseconds()})
	case "type":
		return p.act(ctx, st.Say, "device_type", map[string]any{"text": st.Text})
	case "key":
		return p.act(ctx, st.Say, "device_key", map[string]any{"keys": st.Keys})
	case "rotate":
		return p.act(ctx, st.Say, "device_rotate", map[string]any{"orientation": st.Text})
	case "open":
		return p.act(ctx, st.Say, "device_open_app", map[string]any{"app": st.Text})
	case "press":
		if st.Text == string(device.Back) && p.platform == device.IOS {
			// An iPhone goes back with a finger drawn in from the left edge.
			return p.act(ctx, st.Say, "device_swipe", map[string]any{"from_x": .003, "from_y": .5, "to_x": .8, "to_y": .5})
		}
		return p.act(ctx, st.Say, "device_press", map[string]any{"button": st.Text})
	}
	return st.whole()
}

// picture is the screen the run ended on, unless the user has it by then.
func (p *player) picture(ctx context.Context, err error) string {
	if ctx.Err() != nil || err != nil && used(err) {
		return ""
	}
	ctx, cancel := context.WithTimeout(ctx, 20*time.Second)
	defer cancel()
	out, err := p.s.act(ctx, p.who, "", "device_screenshot", p.r.Device, nil)
	if at, ok := out.(map[string]string); ok && err == nil {
		return at["path"]
	}
	return ""
}

// seek finds t on device id's screen once the screen holds still, waiting for it and then scrolling for it as who: down
// to the screen's end, and then back up past where it began, for what a screen left scrolled has above. died says
// whether the app it is in has ended, which no wait helps.
func (s *Service) seek(ctx context.Context, who Agent, id string, t Target, died func(context.Context) error) (device.Element, error) {
	begun, asked, why := time.Now(), false, fmt.Errorf("%s isn't on the screen", cmp.Or("“"+t.short()+"”", "What it looks for"))
	// seen are the screens scrolled from on the way now gone, up once down has ended.
	seen, up := map[string]bool{}, false
	read := ""
	for {
		els, err := s.elements(ctx, id)
		if ctx.Err() != nil {
			return device.Element{}, ctx.Err()
		}
		now, _ := json.Marshal(els)
		// A screen that changed since the last read is still moving: an iPhone drops a tap on icons flying in. Android
		// can't read one that moves at all. One that never holds still, as with a clock, is taken after seekStill.
		still := err == nil && string(now) == read
		read = string(now)
		waited := time.Since(begun)
		e, ok := find(els, t)
		mid := e.Frame.Y + e.Frame.H/2
		shows := ok && mid > .02 && mid < .98
		if shows && (e.Enabled && still || waited > seekStill) {
			return e, nil
		}
		if waited > seekWait {
			if died != nil {
				if err := died(ctx); err != nil {
					return device.Element{}, err
				}
			}
			return device.Element{}, cmp.Or(err, why)
		}
		if err != nil || shows || !ok && waited < seekStill {
			if err := pause(ctx, settle); err != nil {
				return device.Element{}, err
			}
			continue
		}
		if died != nil && !asked {
			if err := died(ctx); err != nil {
				return device.Element{}, err
			}
			asked = true
		}
		// Scrolled to its end, a screen comes back as it was. Where the thing lies is known once it is found, and
		// unknown it is looked for the other way once. After that it is only waited for.
		if seen[string(now)] {
			if ok || up {
				if err := pause(ctx, settle); err != nil {
					return device.Element{}, err
				}
				continue
			}
			seen, up = map[string]bool{}, true
		}
		seen[string(now)] = true
		from, to := .7, .35
		if ok && mid < .02 || !ok && up {
			from, to = to, from
		}
		if _, err := s.act(ctx, who, "Looking for “"+t.short()+"”", "device_swipe", id, map[string]any{"from_x": .5, "from_y": from, "to_x": .5, "to_y": to, "duration_ms": 400}); err != nil {
			return device.Element{}, err
		}
		if err := pause(ctx, settle); err != nil {
			return device.Element{}, err
		}
	}
}
