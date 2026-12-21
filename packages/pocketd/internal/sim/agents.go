package sim

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"slices"
	"strings"

	"github.com/mingo023/zoes-device/tools"

	"pocketd/internal/mcp"
	"pocketd/internal/orch"
)

const listDescription = "List the iOS simulators, Android emulators and phones of this machine and of the linked machines agents may use, and which are running. Pass a device's id to the other device tools."

// Tools are zoes-device's tools for agents, on this machine's devices and on linked machines'. A screenshot is saved
// and answered with its path, since pocketd's tools answer in text.
func (s *Service) Tools() []mcp.Tool {
	var list []mcp.Tool
	for _, t := range s.tools {
		run, about := s.onDevice(t), t.Description
		if t.Name == "device_list" {
			run, about = s.listFor, listDescription
		}
		list = append(list, mcp.Tool{Name: t.Name, Group: "C", Description: about, Schema: t.Schema, Run: run})
	}
	return list
}

// onDevice runs t where the device it names is.
func (s *Service) onDevice(t tools.Tool) func(context.Context, *mcp.Call) (any, error) {
	return func(ctx context.Context, c *mcp.Call) (any, error) {
		var args map[string]json.RawMessage
		var id string
		if json.Unmarshal(c.Args, &args) == nil {
			json.Unmarshal(args["device"], &id)
		}
		machine, local := s.place(id)
		if machine == "" {
			return s.answer(t.Run(ctx, c.Args))
		}
		if err := s.allow(ctx, c, machine); err != nil {
			return nil, err
		}
		args["device"], _ = json.Marshal(local)
		body, err := json.Marshal(args)
		if err != nil {
			return nil, err
		}
		var out ran
		if err := s.call(ctx, machine, http.MethodPost, "api/tools/"+t.Name, bytes.NewReader(body), &out); err != nil {
			return nil, err
		}
		if out.Image != nil {
			return s.answer(tools.Image{Data: out.Image, MimeType: out.MimeType}, nil)
		}
		return out.Result, nil
	}
}

// answer is a tool's result as text can carry it.
func (s *Service) answer(out any, err error) (any, error) {
	img, ok := out.(tools.Image)
	if err != nil || !ok {
		return out, err
	}
	path, err := s.keep(img.Data, ".jpg")
	if err != nil {
		return nil, err
	}
	return map[string]string{"path": path}, nil
}

// ran is a tool's result as it crosses machines.
type ran struct {
	Result   any    `json:"result,omitempty"`
	Image    []byte `json:"image,omitempty"`
	MimeType string `json:"mimeType,omitempty"`
}

// runFor runs a tool here for an agent on the machine at the other end of a Tunnel.
func (s *Service) runFor(w http.ResponseWriter, r *http.Request) {
	i := slices.IndexFunc(s.tools, func(t tools.Tool) bool { return t.Name == r.PathValue("name") })
	if i < 0 {
		http.NotFound(w, r)
		return
	}
	var args json.RawMessage
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 1<<20)).Decode(&args); err != nil {
		reply(w, http.StatusBadRequest, err)
		return
	}
	out, err := s.tools[i].Run(r.Context(), args)
	if err != nil {
		reply(w, http.StatusUnprocessableEntity, err)
		return
	}
	if img, ok := out.(tools.Image); ok {
		reply(w, http.StatusOK, ran{Image: img.Data, MimeType: img.MimeType})
		return
	}
	reply(w, http.StatusOK, ran{Result: out})
}

// listFor lists this machine's devices and those of the machines the user lets agents use.
func (s *Service) listFor(ctx context.Context, _ *mcp.Call) (any, error) {
	list, problems := s.hub.List(ctx)
	all := make([]placed, 0, len(list))
	for _, d := range list {
		all = append(all, placed{Info: d})
	}
	machines, there := s.elsewhere(ctx, s.listWait)
	barred := func(machine string) bool { return s.Machines.Agents(machine) == "nothing" }
	there = slices.DeleteFunc(there, func(d placed) bool { return barred(d.Machine) })
	machines = slices.DeleteFunc(machines, func(m Machine) bool { return barred(m.ID) })
	return map[string]any{"devices": append(all, there...), "problems": problems, "machines": machines}, nil
}

// allow lets c's agent use machine's devices. The user is asked once for an agent on a machine, and again once they
// change what agents may do there.
func (s *Service) allow(ctx context.Context, c *mcp.Call, machine string) error {
	may, key := s.Machines.Agents(machine), c.Caller.ID+" "+machine
	if may == "nothing" || may == "" {
		// What was allowed before ended here: put back as it was, the machine asks again.
		s.mu.Lock()
		delete(s.allowed, key)
		s.mu.Unlock()
		return &orch.Failure{Code: orch.CodeForbidden, Message: "That machine isn't available to agents"}
	}
	s.mu.Lock()
	as, ok := s.allowed[key]
	s.mu.Unlock()
	if ok && as == may {
		return nil
	}
	gate, ok := c.Host.(interface {
		AuthorizeMachine(context.Context, string, string, string, string, bool) (string, error)
	})
	if !ok {
		return &orch.Failure{Code: orch.CodeUnavailable, Message: "Machine approval is unavailable"}
	}
	if _, err := gate.AuthorizeMachine(ctx, c.Caller.ID, machine, "device", "Use its simulators and devices", false); err != nil {
		return err
	}
	s.mu.Lock()
	s.allowed[key] = may
	s.mu.Unlock()
	return nil
}

// Closed forgets what agent was allowed.
func (s *Service) Closed(agent string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for key := range s.allowed {
		if strings.HasPrefix(key, agent+" ") {
			delete(s.allowed, key)
		}
	}
}
