package sim

import (
	"bufio"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/mingo023/zoes-device/device"
	"github.com/mingo023/zoes-device/hub"

	"pocketd/internal/mcp"
	"pocketd/internal/proto"
)

// desk is a machine with one Android phone, which two agents, "a" and "b", can use.
func desk(t *testing.T) (*Service, *phones) {
	t.Helper()
	p := &phones{list: []device.Info{{ID: "U1", Name: "Pixel", Platform: device.Android, Booted: true}}, pressed: make(chan string, 8)}
	s := serve(t.TempDir(), hub.New(p))
	t.Cleanup(func() { s.Close() })
	return s, p
}

func ask(s *Service, agent, tool, args string) error {
	list := s.Tools()
	i := slices.IndexFunc(list, func(m mcp.Tool) bool { return m.Name == tool })
	_, err := list[i].Run(context.Background(), &mcp.Call{Host: &agentHost{}, Args: json.RawMessage(args), Caller: proto.AgentSummary{ID: agent, Title: "Chat " + agent}})
	return err
}

func userDoes(t *testing.T, s *Service, id, what, body string) {
	t.Helper()
	w := httptest.NewRecorder()
	s.ServeHTTP(w, httptest.NewRequest(http.MethodPost, s.Path(true)+"api/devices/"+id+"/"+what, strings.NewReader(body)))
	if w.Code != http.StatusOK {
		t.Fatalf("%s: %d %s", what, w.Code, w.Body)
	}
}

const home = `{"button":"home"}`

func refused(t *testing.T, err error, with string) {
	t.Helper()
	if err == nil || !strings.Contains(err.Error(), with) {
		t.Fatalf("%v, want one that says %q", err, with)
	}
}

func ok(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func TestADeviceIsTheFirstAgentsToActOnItUntilItIsDone(t *testing.T) {
	s, _ := desk(t)
	ok(t, ask(s, "a", "device_ui", `{}`))
	ok(t, ask(s, "b", "device_press", home))
	refused(t, ask(s, "a", "device_press", home), `"Chat b" is using this device`)
	ok(t, ask(s, "a", "device_ui", `{}`))
	if got := list(t, s, true).Devices[0].UsedBy; got == nil || got.ID != "b" {
		t.Fatalf("%+v", got)
	}
	ok(t, ask(s, "b", "device_release", `{}`))
	ok(t, ask(s, "a", "device_press", home))
	s.Closed("a")
	ok(t, ask(s, "b", "device_press", home))
}

func TestAnAgentGoneQuietLetsItsDeviceGoUnlessTheUserTookIt(t *testing.T) {
	s, _ := desk(t)
	s.idleAfter = 0
	ok(t, ask(s, "a", "device_press", home))
	ok(t, ask(s, "b", "device_press", home))
	s.idleAfter = time.Hour
	ok(t, ask(s, "b", "device_press", home))
	userDoes(t, s, "U1", "use", `{"taken":true}`)
	s.idleAfter = 0
	refused(t, ask(s, "a", "device_press", home), "is using this device")
}

func TestAnAgentLooksAgainAfterTheUserUsedItsDevice(t *testing.T) {
	s, _ := desk(t)
	ok(t, ask(s, "a", "device_press", home))
	userDoes(t, s, "U1", "input", `{"type":"press","button":"home"}`)
	refused(t, ask(s, "a", "device_press", home), "since you last looked")
	ok(t, ask(s, "a", "device_ui", `{}`))
	ok(t, ask(s, "a", "device_press", home))
}

func TestADeviceTakenOverIsTheUsersUntilTheyGiveItBack(t *testing.T) {
	s, _ := desk(t)
	ok(t, ask(s, "a", "device_press", home))
	userDoes(t, s, "U1", "use", `{"taken":true}`)
	refused(t, ask(s, "a", "device_press", home), "took this device over")
	ok(t, ask(s, "a", "device_ui", `{}`))
	userDoes(t, s, "U1", "use", `{"taken":false}`)
	refused(t, ask(s, "a", "device_press", home), "since you last looked")
	ok(t, ask(s, "a", "device_ui", `{}`))
	ok(t, ask(s, "a", "device_press", home))
}

func TestADeviceTheUserTookStaysTheirsWhenItsAgentIsDoneWithIt(t *testing.T) {
	for _, leaves := range []string{"lets it go", "has its chat closed"} {
		t.Run(leaves, func(t *testing.T) {
			s, _ := desk(t)
			ok(t, ask(s, "a", "device_press", home))
			userDoes(t, s, "U1", "use", `{"taken":true}`)
			if leaves == "lets it go" {
				ok(t, ask(s, "a", "device_release", `{}`))
			} else {
				s.Closed("a")
			}
			refused(t, ask(s, "b", "device_press", home), "is using this device")
			if u, _ := s.useNow("U1"); !u.Taken {
				t.Fatalf("the page shows %+v", u)
			}
			userDoes(t, s, "U1", "use", `{"taken":false}`)
			if u, _ := s.useNow("U1"); u.Agent != nil {
				t.Fatalf("given back, it is still %+v", u)
			}
			ok(t, ask(s, "b", "device_press", home))
		})
	}
}

func TestADeviceTakenWhileItsAgentWasLeavingStaysTheUsers(t *testing.T) {
	s, _ := desk(t)
	_, done, err := s.guard(context.WithValue(t.Context(), useKey{}, &use{agent: Agent{ID: "a"}}), "U1", "Turning it")
	ok(t, err)
	s.Closed("a")
	taken := make(chan struct{})
	go func() {
		s.take(context.Background(), "U1")
		close(taken)
	}()
	for u, _ := s.useNow("U1"); !u.Taken; u, _ = s.useNow("U1") {
		time.Sleep(time.Millisecond)
	}
	done(nil)
	<-taken
	refused(t, ask(s, "b", "device_press", home), "is using this device")
	userDoes(t, s, "U1", "use", `{"taken":false}`)
	ok(t, ask(s, "b", "device_press", home))
}

func TestWhatAnAgentDidLeavesThePageAMomentAfterItEnded(t *testing.T) {
	s, _ := desk(t)
	s.doingFor = 20 * time.Millisecond
	ok(t, ask(s, "a", "device_press", home))
	u, news := s.useNow("U1")
	if u.Doing != "Pressing home" {
		t.Fatalf("right after, the page says %q", u.Doing)
	}
	select {
	case <-news:
	case <-time.After(2 * time.Second):
		t.Fatal("the page was never told")
	}
	if u, _ := s.useNow("U1"); u.Agent == nil || u.Agent.ID != "a" || u.Doing != "" {
		t.Fatalf("%+v", u)
	}
}

func TestWhatAnAgentIsDoingStaysOnThePageWhileItGoesOn(t *testing.T) {
	s, _ := desk(t)
	s.doingFor = time.Millisecond
	ok(t, ask(s, "a", "device_press", home))
	_, done, err := s.guard(context.WithValue(t.Context(), useKey{}, &use{agent: Agent{ID: "a"}}), "U1", "Turning it")
	ok(t, err)
	time.Sleep(20 * time.Millisecond)
	if u, _ := s.useNow("U1"); u.Doing != "Turning it" {
		t.Fatalf("the page says %q", u.Doing)
	}
	done(nil)
}

func TestTakingOverStopsWhatTheAgentIsDoingFirst(t *testing.T) {
	s, _ := desk(t)
	swiped := make(chan error, 1)
	go func() {
		swiped <- ask(s, "a", "device_swipe", `{"from_x":0,"from_y":0,"to_x":1,"to_y":1,"duration_ms":5000}`)
	}()
	for u, _ := s.useNow("U1"); u.Doing != "Swiping"; u, _ = s.useNow("U1") {
		time.Sleep(time.Millisecond)
	}
	start := time.Now()
	userDoes(t, s, "U1", "use", `{"taken":true}`)
	if took := time.Since(start); took > time.Second {
		t.Fatalf("waited %v", took)
	}
	s.mu.Lock()
	if n := len(s.holds["U1"].acts); n != 0 {
		t.Fatalf("%d acts still go on", n)
	}
	s.mu.Unlock()
	refused(t, <-swiped, "took this device over")
}

func TestADeviceGoesFreeOnceWhatItsAgentWasDoingHasEnded(t *testing.T) {
	s, _ := desk(t)
	_, done, err := s.guard(context.WithValue(t.Context(), useKey{}, &use{agent: Agent{ID: "a"}}), "U1", "Turning it")
	ok(t, err)
	s.Closed("a")
	refused(t, ask(s, "b", "device_press", home), "is using this device")
	done(nil)
	ok(t, ask(s, "b", "device_press", home))
}

func TestAgentsOfTwoMachinesMeetAtTheDevice(t *testing.T) {
	s, l, _ := here(t)
	mac := l.to["mac"]
	onMac := `{"device":"mac~U1","button":"home"}`
	ok(t, ask(s, "a", "device_press", onMac))
	refused(t, ask(mac, "b", "device_press", home), `"Chat a" is using this device`)
	if got := list(t, s, true).Devices[0].UsedBy; got == nil || got.Title != "Chat a" {
		t.Fatalf("%+v", got)
	}
	userDoes(t, s, "mac~U1", "use", `{"taken":true}`)
	refused(t, ask(s, "a", "device_press", onMac), "took this device over")
	userDoes(t, s, "mac~U1", "use", `{"taken":false}`)
	ok(t, ask(s, "a", "device_release", `{}`))
	ok(t, ask(mac, "b", "device_press", home))
}

func TestAMachineNoLongerAllowedGetsItsDevicesBack(t *testing.T) {
	s, l, _ := here(t)
	mac := l.to["mac"]
	ok(t, ask(s, "a", "device_press", `{"device":"mac~U1","button":"home"}`))
	s.Rechecked()
	refused(t, ask(mac, "b", "device_press", home), "is using this device")
	l.agents["mac"] = "nothing"
	s.Rechecked()
	for until := time.Now().Add(2 * time.Second); ask(mac, "b", "device_press", home) != nil; time.Sleep(time.Millisecond) {
		if time.Now().After(until) {
			t.Fatal("still a's")
		}
	}
}

func TestThePageFollowsWhoUsesADevice(t *testing.T) {
	s, _ := desk(t)
	srv := httptest.NewServer(s)
	defer srv.Close()
	res, err := http.Get(srv.URL + s.Path(true) + "api/devices/U1/use")
	ok(t, err)
	defer res.Body.Close()
	lines := bufio.NewScanner(res.Body)
	next := func() (u Use) {
		for lines.Scan() {
			if data, ok := strings.CutPrefix(lines.Text(), "data: "); ok {
				json.Unmarshal([]byte(data), &u)
				return u
			}
		}
		t.Fatal("no more")
		return
	}
	if u := next(); u.Agent != nil {
		t.Fatalf("%+v", u)
	}
	ok(t, ask(s, "a", "device_press", home))
	if u := next(); u.Agent == nil || u.Agent.Title != "Chat a" || u.Doing != "Pressing home" {
		t.Fatalf("%+v", u)
	}
	userDoes(t, s, "U1", "use", `{"taken":true}`)
	if u := next(); !u.Taken {
		t.Fatalf("%+v", u)
	}
}
