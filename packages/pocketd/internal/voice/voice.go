// Package voice dictates through Claude Code's own /voice in a hidden claude. Ctrl+G hands its input to a
// script that copies the text out, so nothing is submitted.
package voice

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"
	"time"
)

const (
	cols, rows = 200, 40
	outVar     = "ZOES_VOICE_OUT"
)

// readyMarkers are what the idle prompt's hint line can show; it rotates, so either one means claude takes keys.
var readyMarkers = []string{"hold space to speak", "? for shortcuts"}

// ErrNotInstalled is what Config.Find returns when there is no claude to run.
var ErrNotInstalled = errors.New("Claude Code isn't installed on this computer")

var (
	errBusy         = errors.New("Already dictating")
	errNotDictating = errors.New("Not dictating")
	errCancelled    = errors.New("Dictation was cancelled")
	errExited       = errors.New("Claude Code stopped unexpectedly")
	errTimeout      = errors.New("timed out")
)

// noSpeech is the CLI's line when the recording held no words, which Stop reports as nothing said.
const noSpeech = "No speech detected"

var cliErrors = []string{
	"Voice input is failing repeatedly",
	"No audio detected from microphone",
	noSpeech,
	"Voice mode needs SoX",
	"Voice mode couldn't read your Claude.ai sign-in",
	"Claude Code can't use the microphone",
	"Voice mode isn't available here",
}

var claudeArgs = []string{"--safe-mode", "--strict-mcp-config", "--setting-sources", "local", "--tools", "", "--permission-mode", "default",
	"--settings", `{"voice":{"enabled":true,"mode":"hold","autoSubmit":false}}`}

// Config is what Voice needs from its host.
type Config struct {
	// Dir is a folder pocketd owns: the grab script, its output and the empty folder claude runs in.
	Dir string
	// Find is the claude to run and the env to run it in, as a session gets them; ErrNotInstalled when there is none.
	Find func() (exe string, env []string, err error)
}

type timings struct {
	ready, listen, transcribe, grab time.Duration
	firstGap, repeat                time.Duration // the CLI sees no key release: a hold is a Space, a gap, then Spaces
	poll                            time.Duration
	warm, maxHold                   time.Duration
}

var defaultTimings = timings{
	ready: 20 * time.Second, listen: 5 * time.Second, transcribe: 20 * time.Second, grab: 5 * time.Second,
	firstGap: 450 * time.Millisecond, repeat: 33 * time.Millisecond,
	poll: 50 * time.Millisecond,
	warm: 5 * time.Minute, maxHold: 10 * time.Minute,
}

type state int

const (
	idle state = iota
	booting
	ready
	holding
	finishing
)

// Voice owns one hidden claude. Calls come from different conns at once; mu guards the state machine and is
// never held across a wait.
type Voice struct {
	cfg Config
	t   timings

	mu    sync.Mutex
	state state
	sess  *session
	hold  *hold
	// gen counts Starts, so one that lost its process to a Cancel can't end the next one's.
	gen uint64
	// stamp changes with every state, so a timer armed in one can't act in the next.
	stamp uint64
	timer *time.Timer
	// abort ends the Start or Stop in flight.
	abort context.CancelFunc

	checkMu   sync.Mutex
	checked   error
	checkedAt time.Time
}

func New(cfg Config) *Voice { return &Voice{cfg: cfg, t: defaultTimings} }

func (v *Voice) enter(s state) {
	v.state = s
	v.stamp++
	if v.timer != nil {
		v.timer.Stop()
		v.timer = nil
	}
}

// expire ends claude if the state it is called in lasts d: a warm one unused, or a hold left running.
func (v *Voice) expire(d time.Duration) {
	stamp := v.stamp
	v.timer = time.AfterFunc(d, func() {
		v.mu.Lock()
		defer v.mu.Unlock()
		if v.stamp == stamp {
			go v.dropLocked().end()
		}
	})
}

// dropLocked forgets the process and what runs against it, and returns it to be ended once mu is released.
func (v *Voice) dropLocked() *session {
	if v.abort != nil {
		v.abort()
		v.abort = nil
	}
	if v.hold != nil {
		v.hold.stop()
		v.hold = nil
	}
	s := v.sess
	v.sess = nil
	v.enter(idle)
	return s
}

func (s *session) end() {
	if s != nil {
		s.kill()
	}
}

// abandon ends sess and, if the Start of generation gen is still the latest, the state with it.
func (v *Voice) abandon(gen uint64, sess *session) {
	v.mu.Lock()
	if v.gen == gen {
		v.dropLocked()
	}
	v.mu.Unlock()
	sess.end()
}

// current must be called with mu held.
func (v *Voice) current(gen uint64, sess *session) bool { return v.gen == gen && v.sess == sess }

// Start has claude listening, spawning it first when none is warm. It returns once the screen shows it listening.
func (v *Voice) Start(ctx context.Context) error {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	v.mu.Lock()
	if v.state != idle && v.state != ready {
		v.mu.Unlock()
		return errBusy
	}
	sess := v.sess
	v.gen++
	gen := v.gen
	v.enter(booting)
	v.abort = cancel
	v.mu.Unlock()

	if sess != nil {
		select {
		case <-sess.done:
			sess = nil
		default:
		}
	}
	if sess == nil {
		var err error
		if sess, err = v.spawn(); err != nil {
			v.abandon(gen, nil)
			return err
		}
		v.mu.Lock()
		if ctx.Err() != nil || v.gen != gen {
			v.mu.Unlock()
			v.abandon(gen, sess)
			return errCancelled
		}
		v.sess = sess
		v.mu.Unlock()
		go v.watch(sess)
	}

	if err := v.waitScreen(ctx, sess, v.t.ready, isReady); err != nil {
		err = v.explain(ctx, sess, err, notReady)
		v.abandon(gen, sess)
		return err
	}

	h := v.startHold(sess)
	v.mu.Lock()
	if !v.current(gen, sess) {
		v.mu.Unlock()
		h.stop()
		sess.end()
		return errCancelled
	}
	v.hold = h
	v.mu.Unlock()
	if err := v.waitScreen(ctx, sess, v.t.listen, func(s string) bool { return strings.Contains(s, "listening…") }); err != nil {
		h.stop()
		err = v.explain(ctx, sess, err, func(string) error { return errors.New("Claude Code didn't start listening") })
		v.abandon(gen, sess)
		return err
	}
	v.mu.Lock()
	defer v.mu.Unlock()
	if !v.current(gen, sess) {
		return errCancelled
	}
	v.enter(holding)
	v.expire(v.t.maxHold)
	return nil
}

// Stop ends the recording and returns what was said, trimmed; empty when nothing was.
func (v *Voice) Stop(ctx context.Context) (string, error) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	v.mu.Lock()
	if v.state != holding {
		v.mu.Unlock()
		return "", errNotDictating
	}
	sess, h, gen := v.sess, v.hold, v.gen
	v.hold = nil
	v.enter(finishing)
	v.abort = cancel
	v.mu.Unlock()

	h.release()
	text, err := v.finish(ctx, sess)
	if err != nil {
		err = v.explain(ctx, sess, err, func(screen string) error {
			return fmt.Errorf("Claude Code didn't return the dictated text%s", quoteFirst(screen))
		})
		v.abandon(gen, sess)
		if strings.HasPrefix(err.Error(), noSpeech) {
			return "", nil
		}
		return "", err
	}
	v.mu.Lock()
	defer v.mu.Unlock()
	if !v.current(gen, sess) {
		return "", errCancelled
	}
	v.enter(ready)
	v.expire(v.t.warm)
	return text, nil
}

// Heard is the words claude shows while it listens, before it settles them; empty when it isn't listening.
func (v *Voice) Heard() string {
	v.mu.Lock()
	sess, on := v.sess, v.state == holding
	v.mu.Unlock()
	if !on {
		return ""
	}
	return heard(sess.screen())
}

// heard is the prompt box's text: the row that starts with ❯ and the rows it wraps onto, up to the rule under it,
// less the bar that stands for the cursor while claude listens.
func heard(screen string) string {
	var words []string
	in := false
	for line := range strings.Lines(screen) {
		line = strings.TrimSpace(line)
		if rest, ok := strings.CutPrefix(line, "❯"); ok && !in {
			in, line = true, rest
		} else if !in {
			continue
		} else if strings.HasPrefix(line, "─") {
			break
		}
		if line = strings.TrimSpace(line); line != "" {
			words = append(words, line)
		}
	}
	return strings.TrimSpace(strings.TrimRight(strings.Join(words, " "), levelBars))
}

const levelBars = "▁▂▃▄▅▆▇█ "

// Cancel drops a dictation in progress, and what it recorded with it. A warm claude with none is left alone.
func (v *Voice) Cancel(context.Context) error {
	v.mu.Lock()
	if v.state == idle || v.state == ready {
		v.mu.Unlock()
		return nil
	}
	s := v.dropLocked()
	v.mu.Unlock()
	s.end()
	return nil
}

func (v *Voice) Close() {
	v.mu.Lock()
	s := v.dropLocked()
	v.mu.Unlock()
	s.end()
}

// watch forgets a warm sess that exits on its own. A Start or Stop in flight sees the exit itself, and a hold
// reports it when it stops.
func (v *Voice) watch(sess *session) {
	<-sess.done
	v.mu.Lock()
	if v.sess == sess && v.state == ready {
		v.dropLocked()
	}
	v.mu.Unlock()
	sess.end()
}

func (v *Voice) finish(ctx context.Context, sess *session) (string, error) {
	err := v.waitScreen(ctx, sess, v.t.transcribe, func(s string) bool {
		return !strings.Contains(s, "listening…") && !strings.Contains(s, "Transcribing…")
	})
	if err != nil {
		return "", err
	}
	out := filepath.Join(v.cfg.Dir, "out.txt")
	os.Remove(out)
	sess.write("\x07")
	var raw []byte
	err = v.poll(ctx, sess, v.t.grab, func() (bool, error) {
		var rerr error
		raw, rerr = os.ReadFile(out)
		return rerr == nil, nil
	})
	if err != nil {
		return "", err
	}
	os.Remove(out)
	return strings.TrimSpace(string(raw)), nil
}

// waitScreen waits for ok on the screen. A line the CLI prints about why dictation can't work ends the wait as an error.
func (v *Voice) waitScreen(ctx context.Context, sess *session, limit time.Duration, ok func(screen string) bool) error {
	return v.poll(ctx, sess, limit, func() (bool, error) {
		screen := sess.screen()
		if line := cliError(screen); line != "" {
			return false, errors.New(line)
		}
		return ok(screen), nil
	})
}

// poll runs until every poll, until the limit, ctx or the process ends first.
func (v *Voice) poll(ctx context.Context, sess *session, limit time.Duration, until func() (bool, error)) error {
	deadline := time.NewTimer(limit)
	defer deadline.Stop()
	tick := time.NewTicker(v.t.poll)
	defer tick.Stop()
	for {
		if done, err := until(); done || err != nil {
			return err
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-sess.done:
			return errExited
		case <-deadline.C:
			return errTimeout
		case <-tick.C:
		}
	}
}

// explain is the sentence for err: the CLI's own line stays as it is, and a wait that ran out says it its own
// way. A process another call ended reads as a cancel.
func (v *Voice) explain(ctx context.Context, sess *session, err error, timedOut func(screen string) error) error {
	switch {
	case errors.Is(err, errTimeout):
		return timedOut(sess.screen())
	case errors.Is(err, errExited):
		if ctx.Err() != nil {
			return errCancelled
		}
		return fmt.Errorf("%w%s", errExited, quoteFirst(sess.screen()))
	case errors.Is(err, context.Canceled):
		return errCancelled
	}
	return err
}

func isReady(screen string) bool {
	return slices.ContainsFunc(readyMarkers, func(m string) bool { return strings.Contains(screen, m) })
}

func notReady(screen string) error {
	return fmt.Errorf("Claude Code isn't ready for voice%s. Open it in a terminal and finish what it asks", quoteFirst(screen))
}

// quoteFirst is ` (it shows "…")` for the first line of screen when that is short enough to read.
func quoteFirst(screen string) string {
	for line := range strings.Lines(screen) {
		if line = strings.TrimSpace(line); line != "" {
			if len([]rune(line)) > 80 {
				return ""
			}
			return fmt.Sprintf(" (it shows %q)", line)
		}
	}
	return ""
}

// cliError is the CLI's message, without the hint line it shares a row with. The prompt row holds what was said,
// which may read like one.
func cliError(screen string) string {
	for line := range strings.Lines(screen) {
		if strings.HasPrefix(strings.TrimSpace(line), "❯") {
			continue
		}
		for _, p := range cliErrors {
			if i := strings.Index(line, p); i >= 0 {
				return strings.TrimSpace(line[i:])
			}
		}
	}
	return ""
}

type hold struct {
	cancel context.CancelFunc
	done   chan struct{}
}

func (v *Voice) startHold(sess *session) *hold {
	ctx, cancel := context.WithCancel(context.Background())
	h := &hold{cancel, make(chan struct{})}
	go func() {
		defer close(h.done)
		sess.write(" ")
		select {
		case <-ctx.Done():
			return
		case <-time.After(v.t.firstGap):
		}
		tick := time.NewTicker(v.t.repeat)
		defer tick.Stop()
		for {
			sess.write(" ")
			select {
			case <-ctx.Done():
				return
			case <-tick.C:
			}
		}
	}()
	return h
}

func (h *hold) stop() { h.cancel() }

func (h *hold) release() {
	h.cancel()
	<-h.done
}

func (v *Voice) spawn() (*session, error) {
	exe, env, err := v.cfg.Find()
	if err != nil {
		return nil, err
	}
	script := filepath.Join(v.cfg.Dir, grabScriptName)
	cwd := filepath.Join(v.cfg.Dir, "cwd")
	if err := os.MkdirAll(cwd, 0o700); err != nil {
		return nil, err
	}
	if err := os.WriteFile(script, []byte(grabScript), 0o700); err != nil {
		return nil, err
	}
	env = withVars(env, audioSession(env, os.Environ())...)
	env = withVars(env, "TERM=xterm-256color", "CLAUDE_CODE_SANDBOXED=1", "VISUAL="+script, "EDITOR="+script, outVar+"="+filepath.Join(v.cfg.Dir, "out.txt"))
	con, err := startConsole(exe, claudeArgs, env, cwd, cols, rows)
	if err != nil {
		return nil, err
	}
	return newSession(con, cols, rows)
}

var audioVars = []string{"XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PIPEWIRE_RUNTIME_DIR", "WAYLAND_DISPLAY", "DISPLAY"}

// audioSession fills the sound-server vars the login env leaves out from pocketd's own env. On Linux a pocketd
// started without XDG_RUNTIME_DIR still finds the sound server where systemd puts it.
func audioSession(env, own []string) []string {
	has := func(list []string, k string) string {
		for _, kv := range list {
			if name, v, _ := strings.Cut(kv, "="); name == k && v != "" {
				return v
			}
		}
		return ""
	}
	var out []string
	for _, k := range audioVars {
		if has(env, k) != "" {
			continue
		}
		v := has(own, k)
		if v == "" && k == "XDG_RUNTIME_DIR" && runtime.GOOS == "linux" {
			v = fmt.Sprintf("/run/user/%d", os.Getuid())
		}
		if v != "" {
			out = append(out, k+"="+v)
		}
	}
	return out
}

func withVars(env []string, vars ...string) []string {
	same := func(a, b string) bool {
		if runtime.GOOS == "windows" {
			return strings.EqualFold(a, b)
		}
		return a == b
	}
	out := make([]string, 0, len(env)+len(vars))
	for _, kv := range env {
		k, _, _ := strings.Cut(kv, "=")
		replaced := false
		for _, nv := range vars {
			if nk, _, _ := strings.Cut(nv, "="); same(k, nk) {
				replaced = true
				break
			}
		}
		if !replaced {
			out = append(out, kv)
		}
	}
	return append(out, vars...)
}
