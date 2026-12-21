package sim

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/http"
	"net/http/httputil"
	"net/url"
	"strings"
	"sync"
	"time"

	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"
)

// Machine is a linked machine, whose devices show here beside this one's. Error is why they don't.
type Machine struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Error string `json:"error,omitempty"`
}

type Machines interface {
	// Online is the linked machines that answer now.
	Online() []Machine
	// Dial opens a conn to the devices of the pocketd on machine id, whose Tunnel serves it.
	Dial(id string) (net.Conn, error)
	// Agents is what the user lets agents from here do on machine id, "" for a machine not linked.
	Agents(id string) string
}

const (
	// pageWait is how long the page's list is held for linked machines: past it they show as last heard.
	pageWait = 500 * time.Millisecond
	// listWait bounds one machine's answer, whose own backends may take the 5 seconds zoes-device gives them.
	listWait = 8 * time.Second
	maxReply = 64 << 20
)

// linked is one linked machine as last heard.
type linked struct {
	http *http.Transport

	mu      sync.Mutex
	devices []placed
	err     error
	heard   bool
	// asking closes when the answer being waited for is in; nil while none is.
	asking chan struct{}
}

// placed is a device, the machine it is on, "" for this one, and the chat whose agent uses it.
type placed struct {
	device.Info
	Machine string `json:"machine,omitempty"`
	UsedBy  *Agent `json:"usedBy,omitempty"`
	// Steady is the name notes on it go by.
	Steady string `json:"steady,omitempty"`
}

// deviceID names a device on machine among every machine's. Machine ids are slugs, so the first ~ ends one.
func deviceID(machine, id string) string { return machine + "~" + id }

// place reads deviceID back. An id that names no linked machine is one of this machine's, as an AVD's with a ~ in it is.
func (s *Service) place(id string) (machine, local string) {
	m, rest, ok := strings.Cut(id, "~")
	if !ok || s.Machines == nil || s.Machines.Agents(m) == "" {
		return "", id
	}
	return m, rest
}

func (s *Service) linkedTo(machine string) *linked {
	s.mu.Lock()
	defer s.mu.Unlock()
	if l := s.linked[machine]; l != nil {
		return l
	}
	l := &linked{http: &http.Transport{
		DialContext:         func(context.Context, string, string) (net.Conn, error) { return s.Machines.Dial(machine) },
		MaxIdleConnsPerHost: 4,
		IdleConnTimeout:     30 * time.Second,
		DisableCompression:  true,
	}}
	s.linked[machine] = l
	return l
}

// elsewhere asks every linked machine for its devices at once, waits up to wait for the answers, and returns what each
// last said: one slow machine delays no other's.
func (s *Service) elsewhere(ctx context.Context, wait time.Duration) ([]Machine, []placed) {
	if s.Machines == nil {
		return []Machine{}, nil
	}
	ctx, cancel := context.WithTimeout(ctx, wait)
	defer cancel()
	machines := s.Machines.Online()
	for _, m := range machines {
		s.ask(m.ID)
	}
	out, devices := make([]Machine, 0, len(machines)), []placed(nil)
	for _, m := range machines {
		l := s.linkedTo(m.ID)
		l.mu.Lock()
		asking := l.asking
		l.mu.Unlock()
		if asking != nil {
			select {
			case <-asking:
			case <-ctx.Done():
			}
		}
		l.mu.Lock()
		if l.heard {
			if l.err != nil {
				m.Error = l.err.Error()
			}
			for _, d := range l.devices {
				d.ID, d.Machine = deviceID(m.ID, d.ID), m.ID
				d.Steady = steady(d)
				devices = append(devices, d)
			}
		}
		l.mu.Unlock()
		out = append(out, m)
	}
	return out, devices
}

// ask has machine's devices listed again, unless an answer is on its way.
func (s *Service) ask(machine string) {
	l := s.linkedTo(machine)
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.asking != nil {
		return
	}
	done := make(chan struct{})
	l.asking = done
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), s.listWait)
		defer cancel()
		var got struct{ Devices []placed }
		err := s.call(ctx, machine, http.MethodGet, "api/devices", nil, &got)
		l.mu.Lock()
		l.err, l.heard, l.asking = err, true, nil
		// One late answer doesn't take the devices on the canvas off it.
		if !errors.Is(err, errLate) {
			l.devices = got.Devices
		}
		l.mu.Unlock()
		close(done)
	}()
}

// call sends machine one request and reads the JSON it answers into out.
func (s *Service) call(ctx context.Context, machine, method, route string, body io.Reader, out any) error {
	b, err := s.fetch(ctx, machine, method, route, body)
	if err != nil {
		return err
	}
	return json.Unmarshal(b, out)
}

func (s *Service) fetch(ctx context.Context, machine, method, route string, body io.Reader) ([]byte, error) {
	req, err := http.NewRequestWithContext(ctx, method, "http://devices/"+route, body)
	if err != nil {
		return nil, err
	}
	res, err := s.linkedTo(machine).http.RoundTrip(req)
	if err != nil {
		return nil, why(err)
	}
	defer res.Body.Close()
	b, err := io.ReadAll(io.LimitReader(res.Body, maxReply))
	if err != nil {
		return nil, why(err)
	}
	if res.StatusCode != http.StatusOK {
		var v struct{ Error string }
		json.Unmarshal(b, &v)
		// An answer of no shape of ours is one to a call it doesn't know.
		return nil, errors.New(cmp.Or(v.Error, "Update Zoes there to do that"))
	}
	return b, nil
}

var errLate = errors.New("That machine didn't answer in time")

// why is the reason without the address the transport puts before it, which is made up.
func why(err error) error {
	if errors.Is(err, context.DeadlineExceeded) {
		return errLate
	}
	if op, ok := errors.AsType[*net.OpError](err); ok {
		return op.Err
	}
	return err
}

// ownPage is the page of this machine's owner: every linked machine's devices among this one's, the notes on them and the tests.
func (s *Service) ownPage() http.Handler {
	own := http.NewServeMux()
	own.HandleFunc("GET /api/notes", s.watchNotes)
	own.HandleFunc("POST /api/notes", s.pinNotes)
	own.HandleFunc("DELETE /api/notes/{n}", s.removeNote)
	own.HandleFunc("POST /api/notes/{n}/reopen", s.reopenNote)
	own.HandleFunc("POST /api/notes/told", s.tellNotes)
	s.testRoutes(own)
	own.HandleFunc("/", s.everywhere)
	return own
}

func (s *Service) everywhere(w http.ResponseWriter, r *http.Request) {
	const devices = "/api/devices"
	path := r.URL.EscapedPath()
	if path == devices && r.Method == http.MethodGet {
		s.listEverywhere(w, r)
		return
	}
	if rest, ok := strings.CutPrefix(path, devices+"/"); ok {
		id, route, _ := strings.Cut(rest, "/")
		if id, err := url.PathUnescape(id); err == nil {
			if machine, local := s.place(id); machine != "" {
				s.forward(w, r, machine, local, route)
				return
			}
		}
	}
	if machine := r.URL.Query().Get("machine"); path == "/api/new" && machine != "" {
		if s.Machines == nil || s.Machines.Agents(machine) == "" {
			reply(w, http.StatusNotFound, errors.New("That machine isn't linked"))
		} else if sameOrigin(w, r) {
			s.pass(w, r, machine, "api/new")
		}
		return
	}
	s.page.ServeHTTP(w, r)
}

// here is this machine's devices, and what keeps others from showing.
func (s *Service) here(ctx context.Context) ([]placed, []hub.Problem) {
	list, problems := s.hub.List(ctx)
	all := make([]placed, 0, len(list))
	for _, d := range list {
		u, _ := s.useNow(d.ID)
		p := placed{Info: d, UsedBy: u.Agent}
		p.Steady = steady(p)
		all = append(all, p)
	}
	return all, problems
}

func (s *Service) listHere(w http.ResponseWriter, r *http.Request) {
	all, problems := s.here(r.Context())
	reply(w, http.StatusOK, map[string]any{"devices": all, "problems": problems})
}

func (s *Service) listEverywhere(w http.ResponseWriter, r *http.Request) {
	// Asked first, so the time this machine's own tools take counts towards the wait.
	if s.Machines != nil {
		for _, m := range s.Machines.Online() {
			s.ask(m.ID)
		}
	}
	all, problems := s.here(r.Context())
	machines, there := s.elsewhere(r.Context(), pageWait)
	reply(w, http.StatusOK, map[string]any{"devices": append(all, there...), "problems": problems, "machines": machines})
}

// sameOrigin refuses a request from another site's page. The other machine can't: it doesn't know the Origin.
func sameOrigin(w http.ResponseWriter, r *http.Request) bool {
	if o := r.Header.Get("Origin"); o != "" {
		if u, err := url.Parse(o); err != nil || u.Host != r.Host {
			reply(w, http.StatusForbidden, errors.New("that page can't use this"))
			return false
		}
	}
	return true
}

// forward passes a request for one of machine's devices to it, the stream's socket too.
func (s *Service) forward(w http.ResponseWriter, r *http.Request, machine, id, route string) {
	if !sameOrigin(w, r) {
		return
	}
	at := "api/devices/" + url.PathEscape(id) + "/" + route
	if route == "screenshot" && r.Method == http.MethodPost {
		// Taken there and kept here, where the chat it goes to can read it.
		png, err := s.fetch(r.Context(), machine, http.MethodGet, at, nil)
		if err != nil {
			reply(w, http.StatusBadGateway, err)
			return
		}
		path, err := s.keep(png, ".png")
		if err != nil {
			reply(w, http.StatusInternalServerError, err)
			return
		}
		reply(w, http.StatusOK, map[string]string{"path": path})
		return
	}
	s.pass(w, r, machine, at)
}

// pass has machine answer a request itself.
func (s *Service) pass(w http.ResponseWriter, r *http.Request, machine, at string) {
	to, err := url.Parse("http://devices/" + at)
	if err != nil {
		reply(w, http.StatusBadRequest, err)
		return
	}
	to.RawQuery = r.URL.RawQuery
	p := &httputil.ReverseProxy{
		Transport: s.linkedTo(machine).http,
		Rewrite: func(pr *httputil.ProxyRequest) {
			pr.Out.URL, pr.Out.Host = to, ""
			pr.Out.Header.Del("Origin")
		},
		FlushInterval: -1,
		ErrorHandler: func(w http.ResponseWriter, _ *http.Request, err error) {
			reply(w, http.StatusBadGateway, why(err))
		},
	}
	p.ServeHTTP(w, r)
}

// Tunnel serves this machine's devices, and an agent's tools for them, on c, a conn another pocketd of its owner's
// opened, until it closes. It reaches no third machine.
func (s *Service) Tunnel(c net.Conn) {
	l := &oneConn{done: make(chan struct{})}
	// A socket taken over for the stream outlives the server's interest in it, so the conn itself says when it ends.
	l.conn = &endingConn{c, l}
	mux := http.NewServeMux()
	mux.Handle("/api/", s.page)
	mux.HandleFunc("POST /api/tools/{name}", s.runFor)
	mux.HandleFunc("POST /api/release", s.releaseFor)
	srv := &http.Server{Handler: mux, ReadHeaderTimeout: time.Minute}
	srv.Serve(l)
}

type endingConn struct {
	net.Conn
	l *oneConn
}

func (c *endingConn) Close() error {
	defer c.l.Close()
	return c.Conn.Close()
}

// oneConn is a listener for the conn already at hand; its second Accept waits for the end.
type oneConn struct {
	mu    sync.Mutex
	conn  net.Conn
	done  chan struct{}
	close sync.Once
}

func (l *oneConn) Accept() (net.Conn, error) {
	l.mu.Lock()
	c := l.conn
	l.conn = nil
	l.mu.Unlock()
	if c != nil {
		return c, nil
	}
	<-l.done
	return nil, net.ErrClosed
}

func (l *oneConn) Close() error {
	l.close.Do(func() { close(l.done) })
	return nil
}

func (l *oneConn) Addr() net.Addr { return &net.TCPAddr{} }

func reply(w http.ResponseWriter, code int, v any) {
	if err, ok := v.(error); ok {
		v = map[string]string{"error": err.Error()}
	}
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(code)
	json.NewEncoder(w).Encode(v)
}
