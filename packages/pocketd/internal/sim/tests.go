package sim

import (
	"cmp"
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"slices"
	"strings"
	"sync"
	"time"

	"pocketd/internal/mcp"
)

// Test is steps recorded on a device, to run again there or on another. App is the one it starts by opening anew; ""
// starts from the home screen.
type Test struct {
	ID   string `json:"id"`
	Name string `json:"name"`
	App  string `json:"app,omitempty"`
	// AppName finds the app where its id is another.
	AppName string `json:"appName,omitempty"`
	// Device is the name of the one it was recorded on.
	Device string `json:"device"`
	At     int64  `json:"at"`
	Steps  []Step `json:"steps"`
	// Uses is the other apps its steps brought in front, as one opened from the home screen. A run closes them first,
	// or each would go on from where the last run, or the user, left it.
	Uses []string `json:"uses,omitempty"`
}

// said is a test's steps in words.
func said(steps []Step) []string {
	out := make([]string, len(steps))
	for i, st := range steps {
		out[i] = st.Say
	}
	return out
}

// tests is every test kept, those being recorded and how the last runs went.
type tests struct {
	mu   sync.Mutex
	db   *sql.DB
	list []Test
	// recs is the tests being recorded, by device. A nil one is being set up.
	recs map[string]*recording
	// runs is the last of each test on each device.
	runs []*Run
	// news closes when the page has something new to show.
	news chan struct{}
}

func (k *tests) tell() {
	close(k.news)
	k.news = make(chan struct{})
}

func (k *tests) load(db *sql.DB) error {
	rows, err := db.Query(`SELECT test FROM device_tests`)
	if err != nil {
		return err
	}
	defer rows.Close()
	var list []Test
	for rows.Next() {
		var body string
		var t Test
		if err := rows.Scan(&body); err != nil {
			return err
		}
		if err := json.Unmarshal([]byte(body), &t); err != nil {
			return fmt.Errorf("device tests: %w", err)
		}
		list = append(list, t)
	}
	slices.SortStableFunc(list, func(a, b Test) int { return cmp.Compare(a.At, b.At) })
	k.mu.Lock()
	defer k.mu.Unlock()
	k.db, k.list = db, list
	return rows.Err()
}

// put keeps t. k.mu is held.
func (k *tests) put(t Test) error {
	if k.db != nil {
		body, err := json.Marshal(t)
		if err != nil {
			return err
		}
		if _, err := k.db.Exec(`INSERT INTO device_tests (id, test) VALUES (?, ?)`, t.ID, body); err != nil {
			return err
		}
	}
	k.list = append(slices.Clone(k.list), t)
	return nil
}

func (k *tests) remove(id string) error {
	k.mu.Lock()
	defer k.mu.Unlock()
	if k.db != nil {
		if _, err := k.db.Exec(`DELETE FROM device_tests WHERE id = ?`, id); err != nil {
			return err
		}
	}
	k.list = slices.DeleteFunc(slices.Clone(k.list), func(t Test) bool { return t.ID == id })
	k.runs = slices.DeleteFunc(k.runs, func(r *Run) bool {
		if r.Test == id {
			r.stop()
			r.drop()
		}
		return r.Test == id
	})
	k.tell()
	return nil
}

// What the page shows: steps in words only, since what was typed may be a secret.
type (
	shownTest struct {
		ID     string   `json:"id"`
		Name   string   `json:"name"`
		Device string   `json:"device"`
		Steps  []string `json:"steps"`
	}
	shownRecording struct {
		Device string `json:"device"`
		Name   string `json:"name"`
		// By is the chat whose agent records it, if one does.
		By    *Agent   `json:"by,omitempty"`
		Steps []string `json:"steps"`
		// Taken counts the steps as they came, also those since undone.
		Taken int `json:"taken"`
		// Ready is the screen being known as it is now, so a tap can be told from where it is.
		Ready bool `json:"ready"`
		Off   bool `json:"off"`
	}
	shownTests struct {
		Tests      []shownTest      `json:"tests"`
		Recordings []shownRecording `json:"recordings"`
		Runs       []Run            `json:"runs"`
	}
)

func (k *tests) now() (any, <-chan struct{}) {
	k.mu.Lock()
	defer k.mu.Unlock()
	out := shownTests{Tests: []shownTest{}, Recordings: []shownRecording{}, Runs: []Run{}}
	for _, t := range k.list {
		out.Tests = append(out.Tests, shownTest{t.ID, t.Name, t.Device, said(t.Steps)})
	}
	for _, r := range k.recs {
		if r == nil {
			continue
		}
		v := shownRecording{Device: r.device, Name: r.Device, Steps: said(r.Steps), Taken: r.taken, Ready: r.ready(), Off: r.off}
		if r.by.ID != "" {
			v.By = &r.by
		}
		out.Recordings = append(out.Recordings, v)
	}
	slices.SortFunc(out.Recordings, func(a, b shownRecording) int { return strings.Compare(a.Device, b.Device) })
	for _, r := range k.runs {
		out.Runs = append(out.Runs, *r)
	}
	return out, k.news
}

func (s *Service) testRoutes(own *http.ServeMux) {
	own.HandleFunc("GET /api/tests", func(w http.ResponseWriter, r *http.Request) { feed(w, r, s.tests.now) })
	own.HandleFunc("DELETE /api/tests/{id}", func(w http.ResponseWriter, r *http.Request) {
		done(w, s.tests.remove(r.PathValue("id")))
	})
	own.HandleFunc("POST /api/tests/{do}", s.tested)
}

func done(w http.ResponseWriter, err error) {
	if err != nil {
		reply(w, http.StatusUnprocessableEntity, err)
		return
	}
	reply(w, http.StatusOK, map[string]bool{"ok": true})
}

// tested is what the user does with tests: record, step, undo, save, discard, run and stop, on a device.
func (s *Service) tested(w http.ResponseWriter, r *http.Request) {
	var v struct {
		Device, App, AppName, Name, Test string
		Step                             Step
		// Done says the device had the step already, Ago milliseconds before this came.
		Done bool
		Ago  int
	}
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10)).Decode(&v); err != nil {
		reply(w, http.StatusBadRequest, err)
		return
	}
	if v.Device == "" {
		reply(w, http.StatusBadRequest, errors.New("No device"))
		return
	}
	switch r.PathValue("do") {
	case "record":
		done(w, s.record(r.Context(), v.Device, v.App, v.AppName, Agent{}))
	case "step":
		taken, err := s.step(r.Context(), v.Device, v.Step, v.Done, time.Now().Add(-time.Duration(v.Ago)*time.Millisecond))
		if err != nil {
			reply(w, http.StatusUnprocessableEntity, err)
			return
		}
		reply(w, http.StatusOK, map[string]int{"taken": taken})
	case "undo":
		done(w, s.tests.undo(v.Device))
	case "save":
		_, err := s.tests.save(v.Device, v.Name)
		done(w, err)
	case "discard":
		s.tests.discard(v.Device)
		done(w, nil)
	case "run":
		_, err := s.run(r.Context(), v.Device, v.Test, "", Agent{})
		done(w, err)
	case "stop":
		s.tests.stopRun(v.Device)
		done(w, nil)
	default:
		http.NotFound(w, r)
	}
}

// testTools let agents record what they do on a device as a test, and run those kept.
func (s *Service) testTools() []mcp.Tool {
	device := `"device":{"type":"string","description":"Device id from device_list."}`
	return []mcp.Tool{
		{Name: "device_tests", Group: "C", Schema: `{"type":"object","additionalProperties":false,"properties":{},"required":[]}`, Run: s.testsTool,
			Description: "List the tests the user and agents recorded on devices, with their steps."},
		{Name: "device_test_run", Group: "C", Run: s.runTool,
			Schema:      `{"type":"object","additionalProperties":false,"required":["device","test"],"properties":{` + device + `,"test":{"type":"string","description":"Test id from device_tests."},"app":{"type":"string","description":"The app's id on this device, where it differs from the one recorded."}}}`,
			Description: "Run a recorded test on a device, which may be another than it was recorded on, of either platform. Answers whether it passed, or the step it failed at and why, with a screenshot of how it ended. A long one answers \"running\": call again with the same test and device for how it went."},
		{Name: "device_test_record", Group: "C", Run: s.recordTool,
			Schema:      `{"type":"object","additionalProperties":false,"required":["device","action"],"properties":{` + device + `,"action":{"type":"string","enum":["start","check","save","discard"]},"app":{"type":"string","description":"For start: the app to open anew, which each run starts with. The home screen without it."},"text":{"type":"string","description":"For check: the text or label that must show."},"name":{"type":"string","maxLength":80,"description":"For save."}}}`,
			Description: "Record a test: start, do it once with the other device tools, check what must show on the way and at the end, then save. Tap by label or id where there is one, so it also runs on other devices. Each tap, swipe, text and key becomes a step."},
	}
}

func (s *Service) testsTool(context.Context, *mcp.Call) (any, error) {
	type row struct {
		Test     string   `json:"test"`
		Name     string   `json:"name"`
		App      string   `json:"app,omitempty"`
		Recorded string   `json:"recordedOn"`
		Steps    []string `json:"steps"`
	}
	s.tests.mu.Lock()
	defer s.tests.mu.Unlock()
	rows := []row{}
	for _, t := range s.tests.list {
		rows = append(rows, row{t.ID, t.Name, t.App, t.Device, said(t.Steps)})
	}
	return map[string]any{"tests": rows}, nil
}

// mayUse is whether c's agent may use the machine device is on, which the user is asked for a linked one.
func (s *Service) mayUse(ctx context.Context, c *mcp.Call, device string) error {
	if device == "" {
		return errors.New("Pass the device's id from device_list")
	}
	if machine, _ := s.place(device); machine != "" {
		return s.allow(ctx, c, machine)
	}
	return nil
}

func (s *Service) recordTool(ctx context.Context, c *mcp.Call) (any, error) {
	var a struct{ Device, Action, App, Text, Name string }
	if err := json.Unmarshal(c.Args, &a); err != nil {
		return nil, err
	}
	if err := s.mayUse(ctx, c, a.Device); err != nil {
		return nil, err
	}
	switch a.Action {
	case "start":
		return "Recording", s.record(ctx, a.Device, a.App, "", agentOf(c))
	case "check":
		if strings.TrimSpace(a.Text) == "" {
			return nil, errors.New("Pass the text that must show")
		}
		return "It shows", s.check(ctx, agentOf(c), a.Device, a.Text)
	case "save":
		t, err := s.tests.save(a.Device, a.Name)
		return map[string]any{"test": t.ID, "name": t.Name, "steps": said(t.Steps)}, err
	case "discard":
		s.tests.discard(a.Device)
		return "Discarded", nil
	}
	return nil, errors.New("action is start, check, save or discard")
}

// runWait is how long an agent waits for a run: its client gives a tool about a minute.
const runWait = 45 * time.Second

func (s *Service) runTool(ctx context.Context, c *mcp.Call) (any, error) {
	var a struct{ Device, Test, App string }
	if err := json.Unmarshal(c.Args, &a); err != nil {
		return nil, err
	}
	if err := s.mayUse(ctx, c, a.Device); err != nil {
		return nil, err
	}
	r, err := s.run(ctx, a.Device, a.Test, a.App, agentOf(c))
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithTimeout(ctx, runWait)
	defer cancel()
	v := s.tests.wait(ctx, r)
	out := map[string]any{"result": v.State, "steps": v.Of}
	if v.State != runPassed {
		out["step"], out["doing"] = v.Step, v.Doing
	}
	if v.Why != "" {
		out["why"] = v.Why
	}
	if v.Picture != "" {
		out["screenshot"] = v.Picture
	}
	return out, nil
}
