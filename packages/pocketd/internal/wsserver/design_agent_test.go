package wsserver

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/designagent"
	"pocketd/internal/devices"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

const agentCaps = `["registry.v2","design.v1","design-agent.v1"]`

func desktopHello(p *phone, caps string) map[string]any {
	p.t.Helper()
	p.send(`{"type":"hello","id":"h","clientId":"desktop","protocolVersion":3,"caps":` + caps + `}`)
	hello := p.recv()
	for m := hello; m["type"] != "agent.list"; m = p.recv() {
	}
	return hello
}

// service is an agent's view of the library, resolving a folder to the one registered project.
func (e *designEnv) service(router *designagent.Router) *designagent.Service {
	return &designagent.Service{Store: e.store, Router: router, Project: func(cwd string) (string, bool) {
		var id string
		err := e.db.QueryRow(`SELECT id FROM projects WHERE path = ?`, cwd).Scan(&id)
		return id, err == nil
	}}
}

func withRouter(r *designagent.Router) func(*Server) { return func(s *Server) { s.DesignAgent = r } }

func TestDesignAgentIsOfferedOnlyToALocalOwnerDesktopWithDesignAndARouter(t *testing.T) {
	for name, tc := range map[string]struct {
		who    peer.Principal
		client string
		caps   string
		router bool
		want   bool
	}{
		"local owner desktop":      {peer.OwnerOf(1), "desktop", agentCaps, true, true},
		"another client":           {peer.OwnerOf(1), "c", `["design.v1","design-agent.v1"]`, true, false},
		"without design.v1":        {peer.OwnerOf(1), "desktop", `["registry.v2","design-agent.v1"]`, true, false},
		"no router":                {peer.OwnerOf(1), "desktop", agentCaps, false, false},
		"an owner that isn't here": {peer.OwnerByToken("remote"), "desktop", agentCaps, true, false},
		"a phone":                  {peer.FromDevice(devices.Device{ID: "d1", Scopes: devices.PhoneScopes}), "desktop", agentCaps, true, false},
	} {
		t.Run(name, func(t *testing.T) {
			var opts []func(*Server)
			if tc.router {
				opts = append(opts, withRouter(&designagent.Router{HostID: "h1"}))
			}
			_, p, _ := designServer(t, tc.who, opts...)
			p.send(`{"type":"hello","id":"h","clientId":"` + tc.client + `","protocolVersion":3,"caps":` + tc.caps + `}`)
			m := p.recv()
			if got := strings.Contains(toJSON(m["caps"]), "design-agent.v1"); got != tc.want {
				t.Fatalf("offered %v, want %v: %v", got, tc.want, m)
			}
		})
	}
}

func TestDesignAgentVerbsWithoutTheCapAreMalformed(t *testing.T) {
	_, p, _ := designServer(t, peer.OwnerOf(1), withRouter(&designagent.Router{HostID: "h1"}))
	desktopHello(p, `["registry.v2","design.v1"]`)
	for id, raw := range map[string]string{
		"x": `{"type":"design.bind","id":"x","designId":"0194b3a0-0000-7000-8000-000000000001","agentId":"a2"}`,
		"y": `{"type":"design.reviewResult","id":"y","status":"stale","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":1}`,
	} {
		p.send(raw)
		m := p.answer(id)
		if m["type"] != "error" || m["message"] != "Malformed message" {
			t.Errorf("%s: %v", raw, m)
		}
	}
}

// savedPage saves a page chat a2 rendered as a design in the server's project and returns its id.
func savedPage(t *testing.T, p *phone, render func(id, call, title, html string, ok bool) string) string {
	t.Helper()
	render("a2", "call_1", "Kyoto", "<h1>Kyoto</h1>", true)
	return p.design("imp", map[string]any{"type": "design.import", "agentId": "a2", "callId": "call_1"})["designId"].(string)
}

func TestBindingAChatChecksItsProjectAndAnswersWithTheRevision(t *testing.T) {
	e, p, render := designServer(t, peer.OwnerOf(1), withRouter(&designagent.Router{HostID: "h1"}))
	desktopHello(p, agentCaps)
	mine := savedPage(t, p, render)
	if _, err := e.db.Exec(`INSERT INTO projects (id, path, position) VALUES ('p-other', '/elsewhere', 9)`); err != nil {
		t.Fatal(err)
	}
	if _, err := e.db.Exec(`INSERT INTO designs (id, project_id, origin_host_id, title, content_rev, created_at, updated_at) VALUES ('0194b3a0-0000-7000-8000-000000000009', 'p-other', 'h1', 'Theirs', 1, 1, 1)`); err != nil {
		t.Fatal(err)
	}
	bind := func(id, designID, agent string) map[string]any {
		return p.design(id, map[string]any{"type": "design.bind", "designId": designID, "agentId": agent})
	}
	if m := bind("b1", mine, "a2"); m["type"] != "ack" || m["designId"] != mine || m["contentRev"] != 1.0 {
		t.Fatalf("own design: %v", m)
	}
	for name, tc := range map[string]struct{ design, agent, code string }{
		"another project's design": {"0194b3a0-0000-7000-8000-000000000009", "a2", proto.CodeDesignForbidden},
		"an unknown design":        {"0194b3a0-0000-7000-8000-0000000000aa", "a2", proto.CodeDesignNotFound},
		"a malformed id":           {"nope", "a2", proto.CodeDesignInvalid},
		"a chat in no project":     {mine, "ghost", proto.CodeDesignNoProject},
	} {
		if m := bind("b2", tc.design, tc.agent); m["type"] != "error" || m["code"] != tc.code {
			t.Errorf("%s: %v", name, m)
		}
	}
	if m := bind("b3", mine, "a2"); m["type"] != "ack" {
		t.Fatalf("binding again: %v", m)
	}
}

func TestAnAgentsReviewReachesTheDesktopThatBoundItAndItsResultComesBack(t *testing.T) {
	router := &designagent.Router{HostID: "h1", Timeout: 5 * time.Second}
	e, p, render := designServer(t, peer.OwnerOf(1), withRouter(router))
	desktopHello(p, agentCaps)
	id := savedPage(t, p, render)
	p.design("b", map[string]any{"type": "design.bind", "designId": id, "agentId": "a2"})
	svc := e.service(router)
	caller := designagent.Caller{AgentID: "a2", Cwd: e.project}

	done := make(chan designagent.ReviewOutcome, 1)
	go func() {
		out, err := svc.ReviewDesign(t.Context(), caller, designagent.ReviewArgs{Viewports: []string{"phone"}, Targets: []string{"h1"}})
		if err != nil {
			t.Error(err)
		}
		done <- out
	}()
	var req map[string]any
	for req == nil {
		switch m := p.recv(); m["type"] {
		case "design.review":
			req = m
		case "design.activity":
		}
	}
	if req["agentId"] != "a2" || req["designId"] != id || req["contentRev"] != 1.0 || req["deadline"].(float64) <= float64(time.Now().UnixMilli()) {
		t.Fatalf("request %v", req)
	}
	shot := filepath.Join(t.TempDir(), "phone.png")
	os.WriteFile(shot, []byte("\x89PNG\r\n\x1a\n"), 0o600)
	p.send(`{"type":"design.reviewResult","id":` + q(req["id"].(string)) + `,"status":"ok","designId":` + q(id) + `,"contentRev":1,"captures":[{"viewport":{"name":"phone","width":390,"height":844},"path":` + q(shot) + `,"pixelWidth":780,"pixelHeight":1688,"targets":[{"selector":"h1","matches":1,"box":{"x":0,"y":0,"width":390,"height":40}}]}]}`)
	got := <-done
	if got.Status != "ok" || got.ContentRev != 1 || len(got.Captures) != 1 || got.Captures[0].Path != shot || got.Captures[0].Targets[0].Box.Height != 40 {
		t.Fatalf("outcome %+v", got)
	}
	for m := p.recv(); ; m = p.recv() {
		if m["type"] == "ack" && m["id"] != nil && m["id"] == req["id"] {
			break
		}
	}
}

func TestAReviewNobodyBoundIsUnavailableAndAnAnswerFromAnotherConnectionIsIgnored(t *testing.T) {
	router := &designagent.Router{HostID: "h1", Timeout: 200 * time.Millisecond}
	e, p, render := designServer(t, peer.OwnerOf(1), withRouter(router))
	desktopHello(p, agentCaps)
	id := savedPage(t, p, render)
	svc := e.service(router)
	caller := designagent.Caller{AgentID: "a2", Cwd: e.project}
	out, err := svc.ReviewDesign(t.Context(), caller, designagent.ReviewArgs{})
	if err != nil || out.Status != "unavailable" || out.Reason != designagent.ReasonNotPresenting || out.DesignID != id {
		t.Fatalf("got %+v, %v", out, err)
	}
	p.send(`{"type":"design.reviewResult","id":"nothing-pending","status":"stale","designId":` + q(id) + `,"contentRev":1}`)
	if m := p.answer("nothing-pending"); m["type"] != "ack" {
		t.Fatalf("a stray result: %v", m)
	}
}

func TestADesktopThatClosesMidReviewLeavesItUnavailableAndNoPhantomPresence(t *testing.T) {
	router := &designagent.Router{HostID: "h1", Timeout: 5 * time.Second}
	e, p, render := designServer(t, peer.OwnerOf(1), withRouter(router))
	desktopHello(p, agentCaps)
	id := savedPage(t, p, render)
	p.design("b", map[string]any{"type": "design.bind", "designId": id, "agentId": "a2"})
	svc := e.service(router)
	done := make(chan designagent.ReviewOutcome, 1)
	go func() {
		out, _ := svc.ReviewDesign(t.Context(), designagent.Caller{AgentID: "a2", Cwd: e.project}, designagent.ReviewArgs{})
		done <- out
	}()
	for m := p.recv(); m["type"] != "design.review"; m = p.recv() {
	}
	p.ws.CloseNow()
	if got := <-done; got.Reason != designagent.ReasonDisconnected {
		t.Fatalf("got %+v", got)
	}
	deadline := time.Now().Add(3 * time.Second)
	for {
		out, _ := svc.ReviewDesign(t.Context(), designagent.Caller{AgentID: "a2", Cwd: e.project}, designagent.ReviewArgs{})
		if out.Reason == designagent.ReasonNoDesktop {
			return
		}
		if time.Now().After(deadline) {
			t.Fatalf("the closed desktop still counts: %+v", out)
		}
		time.Sleep(10 * time.Millisecond)
	}
}
