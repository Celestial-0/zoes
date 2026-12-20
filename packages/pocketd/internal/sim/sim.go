// Package sim shows this machine's Android devices, and on a Mac its iOS simulators and devices, on a page pocketd
// serves, and gives agents the same devices as tools, through zoes-device.
package sim

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"github.com/mingo023/zoes-device/android"
	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"
	"github.com/mingo023/zoes-device/ios"
	"github.com/mingo023/zoes-device/server"
	"github.com/mingo023/zoes-device/tools"

	"pocketd/internal/mcp"
)

const Prefix = "/sim/"

type Service struct {
	dir   string
	token string
	hub   *hub.Hub
	page  http.Handler
}

// New serves the devices this machine can reach. env is the environment Android's tools are found and run with.
func New(dir string, env func() []string) *Service {
	b := make([]byte, 16)
	rand.Read(b)
	android.SetEnv(env)
	backends := []device.Backend{&android.Backend{}}
	if runtime.GOOS == "darwin" {
		backends = append([]device.Backend{&ios.Backend{Dir: filepath.Join(dir, "run")}}, backends...)
	}
	h := hub.New(backends...)
	s := &Service{dir: dir, token: hex.EncodeToString(b), hub: h}
	s.page = http.StripPrefix(strings.TrimSuffix(s.Path(), "/"), server.New(h, server.Options{ShotsDir: s.shots()}))
	return s
}

// Path is the page's path on pocketd's listener. The token in it is what lets a request through, since a WebView
// can't send hello.
func (s *Service) Path() string { return Prefix + s.token + "/" }

func (s *Service) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	if !strings.HasPrefix(r.URL.Path, s.Path()) {
		http.NotFound(w, r)
		return
	}
	s.page.ServeHTTP(w, r)
}

// Close ends every device session the page or tools opened.
func (s *Service) Close() error { return s.hub.Close() }

// Tools are zoes-device's tools for agents. A screenshot is saved and answered with its path, since pocketd's tools
// answer in text.
func (s *Service) Tools() []mcp.Tool {
	var list []mcp.Tool
	for _, t := range tools.Tools(s.hub) {
		list = append(list, mcp.Tool{Name: t.Name, Group: "C", Description: t.Description, Schema: t.Schema,
			Run: func(ctx context.Context, c *mcp.Call) (any, error) {
				out, err := t.Run(ctx, c.Args)
				if img, ok := out.(tools.Image); ok && err == nil {
					return s.save(img)
				}
				return out, err
			}})
	}
	return list
}

func (s *Service) save(img tools.Image) (any, error) {
	if err := os.MkdirAll(s.shots(), 0o700); err != nil {
		return nil, err
	}
	path := filepath.Join(s.shots(), fmt.Sprintf("device-%d.jpg", time.Now().UnixNano()))
	if err := os.WriteFile(path, img.Data, 0o600); err != nil {
		return nil, err
	}
	return map[string]string{"path": path}, nil
}

func (s *Service) shots() string { return filepath.Join(s.dir, "shots") }
