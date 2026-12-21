package sim

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"time"

	"github.com/mingo023/zoes-device/tools"
)

// idleAfter lets a device go when its agent has been quiet that long, so one that never says it's done doesn't keep it.
const idleAfter = 10 * time.Minute

// doingFor is how long the page still says what an agent did once it has ended: long enough to read a tap, and not
// for as long as the agent then thinks.
const doingFor = 3 * time.Second

// Agent is a chat whose agent uses a device.
type Agent struct {
	ID    string `json:"id"`
	Title string `json:"title,omitempty"`
	// Test is Zoes doing a test the user runs, which may go on a device they took over.
	Test bool `json:"test,omitempty"`
}

// hold is one agent's use of a device. The machine the device is on keeps it, so agents of two machines meet there too.
type hold struct {
	agent Agent
	at    time.Time
	doing string
	// taken is the user having the device to themselves until they give it back.
	taken bool
	// stepped is the user having used it since the agent last looked, which makes what the agent knows of it old.
	// touches counts those uses, to tell one that came while the agent was looking.
	stepped bool
	touches int
	// acts are the calls doing something to the device now, and acted counts them. leaving is the agent being done
	// with it once they end and the user, if they took it, has given it back.
	acts    map[*act]struct{}
	acted   int
	leaving bool
	// news closes when the page has something new to show.
	news chan struct{}
}

type act struct {
	stop context.CancelCauseFunc
	over chan struct{}
}

func (h *hold) tell() {
	close(h.news)
	h.news = make(chan struct{})
}

func (h *hold) free() {
	h.agent, h.doing, h.taken, h.stepped, h.leaving = Agent{}, "", false, false, false
	h.tell()
}

// held is device's hold, made on first use and cleared of an agent gone quiet. One the user has taken waits for them
// however long they take. s.mu is held.
func (s *Service) held(device string) *hold {
	h := s.holds[device]
	if h == nil {
		h = &hold{acts: map[*act]struct{}{}, news: make(chan struct{})}
		s.holds[device] = h
	}
	if h.agent.ID != "" && !h.taken && len(h.acts) == 0 && time.Since(h.at) > s.idleAfter {
		h.free()
	}
	return h
}

var (
	errTaken   = errors.New("The user took this device over. Leave it until they give it back, and tell them what you still need from it")
	errStepped = errors.New("The user used this device since you last looked. Look at it with device_ui or device_screenshot first")
)

// use is who calls which tool, carried by the call's context to guard, which says in stopped why it ended the call.
// says is what the call does, in other words than the tool's own.
type use struct {
	agent   Agent
	tool    string
	says    string
	stopped error
}

type useKey struct{}

// as runs one of zoes-device's tools for a.
func as(ctx context.Context, a Agent, says string, t tools.Tool, args json.RawMessage) (any, error) {
	u := &use{agent: a, tool: t.Name, says: says}
	out, err := t.Run(context.WithValue(ctx, useKey{}, u), args)
	if u.stopped != nil {
		return nil, u.stopped
	}
	return out, err
}

// guard lets one agent at a time act on a device; looking is free. An agent has a device from its first act on it.
func (s *Service) guard(ctx context.Context, device, does string) (context.Context, func(error), error) {
	u, _ := ctx.Value(useKey{}).(*use)
	if u == nil {
		return nil, nil, errors.New("no agent asks")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	h := s.held(device)
	mine := u.agent.ID != "" && h.agent.ID == u.agent.ID
	if mine {
		h.at = time.Now()
	}
	if does == "" {
		sees, touches := u.tool == "device_ui" || u.tool == "device_screenshot", h.touches
		return ctx, func(err error) {
			s.mu.Lock()
			defer s.mu.Unlock()
			if err == nil && sees && h.agent.ID == u.agent.ID && h.touches == touches && !h.taken {
				h.stepped = false
			}
		}, nil
	}
	// The user took it from its agent, which stays the one to get it back, and must look again as after any use of theirs.
	theirs := h.taken && !mine && u.agent.Test
	if theirs {
		h.touches++
	}
	switch {
	case theirs:
	case h.agent.ID != "" && !mine:
		return nil, nil, fmt.Errorf("The agent of the chat %q is using this device. Use another one, or wait until it's done", cmp.Or(h.agent.Title, "New chat"))
	case h.taken:
		return nil, nil, errTaken
	case h.stepped:
		return nil, nil, errStepped
	}
	if !theirs {
		h.agent, h.at, h.doing = u.agent, time.Now(), cmp.Or(u.says, does)
	}
	ctx, stop := context.WithCancelCause(ctx)
	a := &act{stop, make(chan struct{})}
	h.acts[a] = struct{}{}
	h.acted++
	h.tell()
	return ctx, func(err error) {
		s.mu.Lock()
		defer s.mu.Unlock()
		if cause := context.Cause(ctx); err != nil && errors.Is(cause, errTaken) {
			u.stopped = cause
		}
		stop(nil)
		close(a.over)
		delete(h.acts, a)
		h.at = time.Now()
		if len(h.acts) != 0 {
			return
		}
		if h.leaving && !h.taken {
			h.free()
			return
		}
		s.rest(h)
	}, nil
}

// rest takes what the agent was doing off the page once nothing has been done to the device for doingFor. s.mu is held.
func (s *Service) rest(h *hold) {
	if h.doing == "" {
		return
	}
	acted := h.acted
	time.AfterFunc(s.doingFor, func() {
		s.mu.Lock()
		defer s.mu.Unlock()
		if h.acted == acted && len(h.acts) == 0 && h.doing != "" {
			h.doing = ""
			h.tell()
		}
	})
}

// release ends agent's use of device, or of every device for "". What it was doing is stopped, and the device goes
// free when that has ended. One the user took stays theirs until they give it back, and goes free then.
func (s *Service) release(agent, device string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for id, h := range s.holds {
		if agent == "" || h.agent.ID != agent || device != "" && id != device {
			continue
		}
		if len(h.acts) == 0 && !h.taken {
			h.free()
			continue
		}
		h.leaving = true
		for a := range h.acts {
			a.stop(context.Canceled)
		}
	}
}

// down ends the use of a device that was turned off, whoever had it.
func (s *Service) down(device string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	h := s.holds[device]
	if h == nil {
		return
	}
	if len(h.acts) == 0 {
		h.free()
		return
	}
	// Turning it off may itself be what the agent is doing to it.
	h.leaving = true
}

// touched is the user using device.
func (s *Service) touched(device string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if h := s.held(device); h.agent.ID != "" {
		h.touches++
		h.stepped = true
	}
}

// take gives the user device to themselves, once what its agent is doing to it has stopped.
func (s *Service) take(ctx context.Context, device string) error {
	s.mu.Lock()
	h := s.held(device)
	if h.agent.ID == "" {
		s.mu.Unlock()
		return nil
	}
	h.taken, h.stepped = true, true
	h.touches++
	h.tell()
	var acts []*act
	for a := range h.acts {
		a.stop(errTaken)
		acts = append(acts, a)
	}
	s.mu.Unlock()
	for _, a := range acts {
		select {
		case <-a.over:
		case <-ctx.Done():
			return ctx.Err()
		}
	}
	return nil
}

// give hands device back to its agent, or to anyone once that agent is done with it.
func (s *Service) give(device string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	h := s.held(device)
	if !h.taken {
		return
	}
	h.taken, h.at = false, time.Now()
	if h.leaving && len(h.acts) == 0 {
		h.free()
		return
	}
	h.tell()
}

// Use is who uses a device, as its page shows it.
type Use struct {
	Agent *Agent `json:"agent"`
	Taken bool   `json:"taken"`
	Doing string `json:"doing,omitempty"`
}

// useNow is device's Use, and a channel that closes when it may have changed.
func (s *Service) useNow(device string) (Use, <-chan struct{}) {
	s.mu.Lock()
	defer s.mu.Unlock()
	h := s.held(device)
	if h.agent.ID == "" {
		return Use{}, h.news
	}
	a := h.agent
	return Use{Agent: &a, Taken: h.taken, Doing: h.doing}, h.news
}

// watchUse streams a device's Use.
func (s *Service) watchUse(w http.ResponseWriter, r *http.Request) {
	feed(w, r, func() (any, <-chan struct{}) { return s.useNow(r.PathValue("id")) })
}

// feed streams what now returns as server-sent events, again each time its channel closes. It looks each minute too, so
// an agent gone quiet is let go when nothing else happens.
func feed(w http.ResponseWriter, r *http.Request, now func() (any, <-chan struct{})) {
	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-store")
	out := http.NewResponseController(w)
	tick := time.NewTicker(time.Minute)
	defer tick.Stop()
	for last := ""; ; {
		v, news := now()
		b, _ := json.Marshal(v)
		line := ":\n\n"
		if string(b) != last {
			last, line = string(b), "data: "+string(b)+"\n\n"
		}
		if _, err := w.Write([]byte(line)); err != nil || out.Flush() != nil {
			return
		}
		select {
		case <-r.Context().Done():
			return
		case <-news:
		case <-tick.C:
		}
	}
}

// setUse is the user taking a device over or giving it back.
func (s *Service) setUse(w http.ResponseWriter, r *http.Request) {
	var body struct{ Taken bool }
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&body); err != nil {
		reply(w, http.StatusBadRequest, err)
		return
	}
	if id := r.PathValue("id"); !body.Taken {
		s.give(id)
	} else if err := s.take(r.Context(), id); err != nil {
		reply(w, http.StatusBadGateway, err)
		return
	}
	reply(w, http.StatusOK, map[string]bool{"ok": true})
}
