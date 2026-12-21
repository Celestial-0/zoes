// Package sim shows this machine's Android devices, and on a Mac its iOS simulators and devices, on a page pocketd
// serves, and gives agents the same devices as tools, through zoes-device. The devices of the machines linked to this
// one are among them.
package sim

import (
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"time"

	"github.com/mingo023/zoes-device/android"
	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"
	"github.com/mingo023/zoes-device/ios"
	"github.com/mingo023/zoes-device/server"
	"github.com/mingo023/zoes-device/tools"
)

const Prefix = "/sim/"

type Service struct {
	dir string
	// token lets a request through to this machine's devices, ownToken to those of its linked machines too.
	token, ownToken string
	hub             *hub.Hub
	tools           []tools.Tool
	// page shows this machine's devices, and own those of its linked machines too.
	page, own http.Handler
	// Machines is the linked machines; nil is none. Set before serving.
	Machines Machines
	listWait time.Duration

	mu     sync.Mutex
	linked map[string]*linked
	// allowed is what the user let agents do on a machine when they let one use its devices, by agent and machine.
	allowed map[string]string
	// holds is who uses each of this machine's devices.
	holds     map[string]*hold
	idleAfter time.Duration
	doingFor  time.Duration

	notes notes
	tests tests
}

// New serves the devices this machine can reach. env is the environment Android's tools are found and run with.
func New(dir string, env func() []string) *Service {
	android.SetEnv(env)
	backends := []device.Backend{&android.Backend{}}
	if runtime.GOOS == "darwin" {
		backends = append([]device.Backend{&ios.Backend{Dir: filepath.Join(dir, "run")}}, backends...)
	}
	return serve(dir, hub.New(backends...))
}

func serve(dir string, h *hub.Hub) *Service {
	s := &Service{dir: dir, token: secret(), ownToken: secret(), hub: h, listWait: listWait, linked: map[string]*linked{}, allowed: map[string]string{},
		holds: map[string]*hold{}, idleAfter: idleAfter, doingFor: doingFor, notes: notes{news: make(chan struct{})},
		tests: tests{recs: map[string]*recording{}, news: make(chan struct{})}}
	h.OnDown = s.down
	s.tools = tools.Guarded(h, s.guard)
	page := http.NewServeMux()
	page.HandleFunc("GET /api/devices", s.listHere)
	page.HandleFunc("GET /api/devices/{id}/use", s.watchUse)
	page.HandleFunc("POST /api/devices/{id}/use", s.setUse)
	page.Handle("/", server.New(h, server.Options{ShotsDir: s.shots(), OnInput: s.touched}))
	s.page, s.own = page, s.ownPage()
	return s
}

func secret() string {
	b := make([]byte, 16)
	rand.Read(b)
	return hex.EncodeToString(b)
}

// Path is the page's path on pocketd's listener. The token in it is what lets a request through, since a WebView
// can't send hello. own is for a peer that owns this machine, whose page shows its linked machines' devices too.
func (s *Service) Path(own bool) string {
	if own {
		return Prefix + s.ownToken + "/"
	}
	return Prefix + s.token + "/"
}

func (s *Service) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	for _, own := range []bool{true, false} {
		if !strings.HasPrefix(r.URL.Path, s.Path(own)) {
			continue
		}
		page := s.page
		if own {
			page = s.own
		}
		http.StripPrefix(strings.TrimSuffix(s.Path(own), "/"), page).ServeHTTP(w, r)
		return
	}
	http.NotFound(w, r)
}

// Close ends every device session the page or tools opened.
func (s *Service) Close() error { return s.hub.Close() }

// keep saves a screenshot and returns its path.
func (s *Service) keep(picture []byte, ext string) (string, error) {
	if err := os.MkdirAll(s.shots(), 0o700); err != nil {
		return "", err
	}
	path := filepath.Join(s.shots(), fmt.Sprintf("device-%d%s", time.Now().UnixNano(), ext))
	return path, os.WriteFile(path, picture, 0o600)
}

func (s *Service) shots() string { return filepath.Join(s.dir, "shots") }
