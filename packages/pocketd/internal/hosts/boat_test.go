//go:build unix

package hosts

import (
	"context"
	"encoding/json"
	"errors"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"pocketd/internal/boat"
	"pocketd/internal/boat/boattest"
	"pocketd/internal/idlestop"
)

// boatRig is a started Manager on a fake Boat account, with stand-ins for ssh and ssh-keygen: ssh logs each run,
// writes boat.json, answers the probe with no pocketd running, and fails anything else.
type boatRig struct {
	m      *Manager
	srv    *boattest.Server
	bin    string
	remote string
	// signedOut drops the account while the host supervisors keep reading it.
	signedOut *atomic.Bool
}

func newBoatRig(t *testing.T) *boatRig {
	t.Helper()
	bin, remote := t.TempDir(), t.TempDir()
	scripts := map[string]string{
		"ssh": `#!/bin/sh
echo "$*" >> '` + bin + `/ssh.log'
case "$*" in
*boat.json*) cat > '` + remote + `/boat.json'; exit 0 ;;
*pocketd.sock*) printf '/home/user\nstopped\n'; exit 0 ;;
esac
exit 1
`,
		"ssh-keygen": `#!/bin/sh
while [ "$1" != "-f" ]; do shift; done
echo PRIVATE > "$2"
echo 'ssh-ed25519 AAAATEST zoes' > "$2.pub"
`,
	}
	for name, body := range scripts {
		if err := os.WriteFile(filepath.Join(bin, name), []byte(body), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	m, err := openManager(t, Paths{Home: t.TempDir(), RemoteDir: ".cp"}, func() []string { return []string{"PATH=" + bin + ":/bin:/usr/bin"} }, "1.2.0", "Mac")
	if err != nil {
		t.Fatal(err)
	}
	srv := boattest.New("boat_k")
	t.Cleanup(srv.Close)
	c := boat.New(srv.URL+"/api/v1", boat.Static("boat_k"))
	signedOut := new(atomic.Bool)
	m.Boat = func() *boat.Client {
		if signedOut.Load() {
			return nil
		}
		return c
	}
	m.boatPoll = 10 * time.Millisecond
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(func() {
		cancel()
		m.settle(t)
	})
	m.Start(ctx)
	return &boatRig{m, srv, bin, remote, signedOut}
}

// settle waits for m's supervisors and installs to end after its context did, as their ssh writes in the test's temp
// dirs, which can't be removed meanwhile.
func (m *Manager) settle(t *testing.T) {
	t.Helper()
	m.mu.Lock()
	sups := slices.Collect(maps.Values(m.sups))
	m.mu.Unlock()
	for _, s := range sups {
		<-s.done
	}
	eventually(t, "installs to end", func() bool {
		m.mu.Lock()
		defer m.mu.Unlock()
		for id := range m.creating {
			// One whose link found no pocketd is about to install.
			if m.links[id].Failure == FailNotRunning {
				return false
			}
		}
		return len(m.work) == 0
	})
}

func (r *boatRig) ssh() []string {
	b, _ := os.ReadFile(filepath.Join(r.bin, "ssh.log"))
	return strings.Split(strings.TrimSpace(string(b)), "\n")
}

func (r *boatRig) link(id string) Link {
	r.m.mu.Lock()
	defer r.m.mu.Unlock()
	return r.m.links[id]
}

func (r *boatRig) create(t *testing.T) Entry {
	t.Helper()
	e, err := r.m.CreateBoat(context.Background(), "cloud-1", "", func(string) func(Progress) { return func(Progress) {} })
	if err != nil {
		t.Fatal(err)
	}
	return e
}

func TestANewBoatMachineGetsBoatJsonWithItsSandboxThenAnInstall(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	if e.Boat == "" || e.Name != "cloud-1" {
		t.Fatalf("entry = %+v", e)
	}
	var cfg idlestop.Config
	var raw []byte
	// The stand-in ssh creates the file before it writes it.
	eventually(t, "boat.json on the machine", func() bool {
		raw, _ = os.ReadFile(filepath.Join(r.remote, "boat.json"))
		return json.Unmarshal(raw, &cfg) == nil
	})
	if cfg.Sandbox != e.Boat || cfg.IdleMinutes != IdleMinutes {
		t.Fatalf("boat.json = %s", raw)
	}
	sb, _ := r.srv.Get(e.Boat)
	if !slices.Contains(sb.Keys, "ssh-ed25519 AAAATEST zoes") {
		t.Fatalf("sandbox keys = %q", sb.Keys)
	}
	h, _ := r.m.host(e.ID)
	if h.Target.Addr != "127.0.0.1" || h.Target.User != "user" || h.Target.Port != 22 {
		t.Fatalf("target = %+v", h.Target)
	}
	known, _ := os.ReadFile(r.m.paths.KnownHosts(e.ID))
	if string(known) != "127.0.0.1 ssh-ed25519 HOSTKEY"+e.Boat+"\n" {
		t.Fatalf("known_hosts = %q", known)
	}
}

func TestAStoppedSandboxIsAsleepAndNeverRunsSSH(t *testing.T) {
	r := newBoatRig(t)
	r.srv.Hold()
	e := r.create(t)
	eventually(t, "waking while it starts", func() bool { return r.link(e.ID).State == StateWaking })
	// Stopped before it ever ran: nobody asks it to wake again, since the create's wish ends only once it runs.
	r.m.mu.Lock()
	delete(r.m.awake, e.ID)
	r.m.mu.Unlock()
	r.srv.SetState(e.Boat, "archived")
	eventually(t, "asleep", func() bool { return r.link(e.ID).State == StateAsleep })
	if got := r.ssh(); len(got) != 1 || got[0] != "" {
		t.Fatalf("ssh ran: %q", got)
	}
}

func TestWakeResumesTheSandboxAndRepinsItsNewAddressAndHostKey(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	eventually(t, "boat.json", func() bool { _, err := os.Stat(filepath.Join(r.remote, "boat.json")); return err == nil })
	if err := r.m.Sleep(context.Background(), e.ID); err != nil {
		t.Fatal(err)
	}
	eventually(t, "asleep after Sleep", func() bool { return r.link(e.ID).State == StateAsleep })
	if sb, _ := r.srv.Get(e.Boat); sb.State != "archived" {
		t.Fatalf("sandbox = %q", sb.State)
	}
	r.srv.IP, r.srv.Endpoint = "2a01::9", "relay.example:40022"
	if err := r.m.Wake(e.ID); err != nil {
		t.Fatal(err)
	}
	eventually(t, "the new address", func() bool { h, _ := r.m.host(e.ID); return h.Target.Addr == "relay.example" })
	h, _ := r.m.host(e.ID)
	if h.Target.Port != 40022 {
		t.Fatalf("target = %+v", h.Target)
	}
	if sb, _ := r.srv.Get(e.Boat); sb.State != "ready" {
		t.Fatalf("sandbox = %q", sb.State)
	}
	known, _ := os.ReadFile(r.m.paths.KnownHosts(e.ID))
	if !strings.HasPrefix(string(known), "[relay.example]:40022 ssh-ed25519 HOSTKEY") {
		t.Fatalf("known_hosts = %q", known)
	}
	r.m.mu.Lock()
	wanted := r.m.awake[e.ID]
	r.m.mu.Unlock()
	if wanted {
		t.Fatal("still asked awake once running, so the next stop would wake it again")
	}
}

func TestRemovingABoatHostDeletesItsSandboxAndKeepsTheHostWithoutAnAccount(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	r.signedOut.Store(true)
	if err := r.m.Remove(e.ID, false); !errors.Is(err, ErrNoBoat) {
		t.Fatalf("err = %v", err)
	}
	if _, ok := r.m.host(e.ID); !ok {
		t.Fatal("the host went though its sandbox stays")
	}
	r.signedOut.Store(false)
	if err := r.m.Remove(e.ID, true); err != nil {
		t.Fatal(err)
	}
	if _, ok := r.srv.Get(e.Boat); ok {
		t.Fatal("the sandbox stays")
	}
}

func TestWakeAndSleepRefuseAHostThatIsntBoat(t *testing.T) {
	r := newBoatRig(t)
	devbox, err := r.m.Add(alias("devbox"), "")
	if err != nil {
		t.Fatal(err)
	}
	if err := r.m.Wake(devbox.ID); !errors.Is(err, ErrNotBoat) {
		t.Fatalf("wake: %v", err)
	}
	if err := r.m.Sleep(context.Background(), devbox.ID); !errors.Is(err, ErrNotBoat) {
		t.Fatalf("sleep: %v", err)
	}
	if _, err := r.m.CreateBoat(context.Background(), "x", "", func(string) func(Progress) { return func(Progress) {} }); err != nil {
		t.Fatalf("create with an account: %v", err)
	}
	r.signedOut.Store(true)
	if _, err := r.m.CreateBoat(context.Background(), "x", "", nil); !errors.Is(err, ErrNoBoat) {
		t.Fatalf("create without: %v", err)
	}
}

func TestAMessageToAnAsleepBoatMachineWakesItAndWaitsInsteadOfFailingOffline(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	eventually(t, "boat.json", func() bool { _, err := os.Stat(filepath.Join(r.remote, "boat.json")); return err == nil })
	if err := r.m.Sleep(context.Background(), e.ID); err != nil {
		t.Fatal(err)
	}
	eventually(t, "asleep", func() bool { return r.link(e.ID).State == StateAsleep })
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	err := r.m.Send(ctx, e.ID, map[string]any{"type": "agent.prompt"})
	if !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("err = %v, want a wait for the machine", err)
	}
	if sb, _ := r.srv.Get(e.Boat); sb.State != "ready" {
		t.Fatalf("sandbox = %q, want woken", sb.State)
	}
}

func TestAMessageToAnOfflineSSHHostStillFailsAtOnce(t *testing.T) {
	r := newBoatRig(t)
	devbox, err := r.m.Add(alias("devbox"), "")
	if err != nil {
		t.Fatal(err)
	}
	if _, offline := errors.AsType[Offline](r.m.Send(context.Background(), devbox.ID, map[string]any{})); !offline {
		t.Fatal("want Offline")
	}
}

func TestAMessageToAnAsleepBoatMachineFailsAtOnceWithoutAnAccount(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	eventually(t, "boat.json", func() bool { _, err := os.Stat(filepath.Join(r.remote, "boat.json")); return err == nil })
	if err := r.m.Sleep(context.Background(), e.ID); err != nil {
		t.Fatal(err)
	}
	r.signedOut.Store(true)
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	if _, offline := errors.AsType[Offline](r.m.Send(ctx, e.ID, map[string]any{})); !offline {
		t.Fatal("want Offline at once")
	}
}

func TestAHostKeyWithANewlineIsNeverPinned(t *testing.T) {
	r := newBoatRig(t)
	r.srv.HostKey = "ssh-ed25519 OK\n@cert-authority * ssh-ed25519 EVIL"
	e := r.create(t)
	eventually(t, "the wake to fail", func() bool { s := r.link(e.ID).State; return s == StateFailed || s == StateRetrying })
	known, _ := os.ReadFile(r.m.paths.KnownHosts(e.ID))
	if strings.Contains(string(known), "cert-authority") {
		t.Fatalf("known_hosts = %q", known)
	}
}

func TestAnInstallFromTheMenuLeavesBoatJsonSoTheMachineCanSleep(t *testing.T) {
	r := newBoatRig(t)
	e := r.create(t)
	eventually(t, "boat.json", func() bool { _, err := os.Stat(filepath.Join(r.remote, "boat.json")); return err == nil })
	os.Remove(filepath.Join(r.remote, "boat.json"))
	eventually(t, "the first install to end", func() bool {
		r.m.mu.Lock()
		defer r.m.mu.Unlock()
		return !r.m.installs[e.ID]
	})
	if err := r.m.Install(e.ID, false, "", func(Progress) {}); err != nil {
		t.Fatal(err)
	}
	eventually(t, "boat.json again", func() bool { _, err := os.Stat(filepath.Join(r.remote, "boat.json")); return err == nil })
	// The install goes on writing to the temp dirs after boat.json; their cleanup would race it.
	eventually(t, "the install to end", func() bool {
		r.m.mu.Lock()
		defer r.m.mu.Unlock()
		return !r.m.installs[e.ID]
	})
}
