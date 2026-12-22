package voice

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestMain(m *testing.M) {
	if os.Getenv(fakeVar) != "" || os.Getenv("ZOES_FAKE_AUTH") != "" {
		fakeClaude()
		return
	}
	os.Exit(m.Run())
}

var fast = timings{
	ready: 15 * time.Second, listen: 5 * time.Second, transcribe: 5 * time.Second, grab: 5 * time.Second,
	firstGap: 100 * time.Millisecond, repeat: 10 * time.Millisecond,
	poll: 10 * time.Millisecond,
	warm: time.Minute, maxHold: time.Minute,
}

// newVoice is a Voice whose claude is this test binary, told by vars what to do.
func newVoice(t *testing.T, vars ...string) *Voice {
	t.Helper()
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	if len(vars) == 0 || !strings.HasPrefix(vars[0], fakeVar) {
		vars = append([]string{fakeVar + "=boot"}, vars...)
	}
	v := New(Config{Dir: t.TempDir(), Find: func() (string, []string, error) {
		return exe, append(os.Environ(), vars...), nil
	}})
	v.t = fast
	t.Cleanup(v.Close)
	return v
}

func (v *Voice) stateNow() state {
	v.mu.Lock()
	defer v.mu.Unlock()
	return v.state
}

func (v *Voice) process() *session {
	v.mu.Lock()
	defer v.mu.Unlock()
	return v.sess
}

func eventually(t *testing.T, what string, ok func() bool) {
	t.Helper()
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(10 * time.Millisecond) {
		if ok() {
			return
		}
	}
	t.Fatalf("never: %s", what)
}

func dictate(t *testing.T, v *Voice) string {
	t.Helper()
	ctx := context.Background()
	if err := v.Start(ctx); err != nil {
		t.Fatalf("start: %v", err)
	}
	text, err := v.Stop(ctx)
	if err != nil {
		t.Fatalf("stop: %v", err)
	}
	return text
}

func TestStopReturnsTheTranscriptTrimmed(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=  fix the build \n")
	if got := dictate(t, v); got != "fix the build" {
		t.Errorf("got %q", got)
	}
	if v.stateNow() != ready {
		t.Errorf("state %v after a stop, want the process kept warm", v.stateNow())
	}
}

func TestTranscriptHoldsNothingFromTheScreenOrAnEarlierDictation(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=first words|second words")
	first := dictate(t, v)
	warm := v.process()
	second := dictate(t, v)
	if first != "first words" || second != "second words" {
		t.Errorf("got %q then %q", first, second)
	}
	if v.process() != warm {
		t.Error("the second dictation started another process")
	}
}

func TestSecondStartWhileHoldingIsRefused(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=hello")
	ctx := context.Background()
	if err := v.Start(ctx); err != nil {
		t.Fatal(err)
	}
	if err := v.Start(ctx); !errors.Is(err, errBusy) {
		t.Errorf("got %v, want %v", err, errBusy)
	}
	if text, err := v.Stop(ctx); err != nil || text != "hello" {
		t.Errorf("the first dictation was lost: %q %v", text, err)
	}
}

func TestStopWithoutStartIsRefused(t *testing.T) {
	if _, err := newVoice(t).Stop(context.Background()); !errors.Is(err, errNotDictating) {
		t.Errorf("got %v", err)
	}
}

func TestARecordingWithNoWordsStopsWithNothingSaid(t *testing.T) {
	v := newVoice(t, fakeVar+"=nospeech")
	ctx := context.Background()
	if err := v.Start(ctx); err != nil {
		t.Fatal(err)
	}
	if text, err := v.Stop(ctx); text != "" || err != nil {
		t.Errorf("got %q %v", text, err)
	}
	if v.stateNow() != idle {
		t.Errorf("state %v, want the process dropped so the line doesn't stay on screen", v.stateNow())
	}
}

func TestCliErrorLineInsteadOfListeningFailsTheStart(t *testing.T) {
	v := newVoice(t, fakeVar+"=nomic")
	err := v.Start(context.Background())
	if err == nil || !strings.HasPrefix(err.Error(), "No audio detected from microphone") {
		t.Errorf("got %v", err)
	}
	if v.stateNow() != idle {
		t.Errorf("state %v", v.stateNow())
	}
}

// beats is true while the fake behind beat is alive.
func beats(beat string) bool {
	before, _ := os.ReadFile(beat)
	time.Sleep(150 * time.Millisecond)
	after, _ := os.ReadFile(beat)
	return string(before) != string(after)
}

func TestCliThatNeverGetsReadyIsEndedAndSaysWhatItShows(t *testing.T) {
	beat := filepath.Join(t.TempDir(), "beat")
	v := newVoice(t, fakeVar+"=login", "ZOES_FAKE_BEAT="+beat)
	v.t.ready = 500 * time.Millisecond
	err := v.Start(context.Background())
	if err == nil || !strings.Contains(err.Error(), "isn't ready") || !strings.Contains(err.Error(), "Welcome to Claude Code") {
		t.Errorf("got %v", err)
	}
	if v.stateNow() != idle || v.process() != nil {
		t.Errorf("state %v, process %v", v.stateNow(), v.process())
	}
	eventually(t, "the process ends", func() bool { return !beats(beat) })
}

func TestStartAfterTheProcessDiedSpawnsAnother(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=again")
	dictate(t, v)
	dead := v.process()
	dead.kill()
	eventually(t, "the dead process is forgotten", func() bool { return v.process() == nil })
	if got := dictate(t, v); got != "again" {
		t.Errorf("got %q", got)
	}
	if v.process() == dead {
		t.Error("the dead process was reused")
	}
}

func TestHoldLeftPastTheLimitIsCancelled(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=late")
	v.t.maxHold = 200 * time.Millisecond
	if err := v.Start(context.Background()); err != nil {
		t.Fatal(err)
	}
	eventually(t, "the hold is cancelled", func() bool { return v.stateNow() == idle })
	if _, err := v.Stop(context.Background()); !errors.Is(err, errNotDictating) {
		t.Errorf("got %v", err)
	}
}

func TestWarmProcessExitsAfterTheIdleTime(t *testing.T) {
	v := newVoice(t)
	v.t.warm = 200 * time.Millisecond
	dictate(t, v)
	eventually(t, "the warm process exits", func() bool { return v.stateNow() == idle && v.process() == nil })
}

func TestCancelDropsTheRecordingAndTheNextStartWorks(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=kept")
	ctx := context.Background()
	if err := v.Start(ctx); err != nil {
		t.Fatal(err)
	}
	if err := v.Cancel(ctx); err != nil {
		t.Fatal(err)
	}
	if _, err := v.Stop(ctx); !errors.Is(err, errNotDictating) {
		t.Errorf("got %v", err)
	}
	if got := dictate(t, v); got != "kept" {
		t.Errorf("got %q", got)
	}
}

func TestCancelWhileStartingEndsTheStart(t *testing.T) {
	v := newVoice(t, fakeVar+"=login")
	started := make(chan error)
	go func() { started <- v.Start(context.Background()) }()
	eventually(t, "the process is up", func() bool { return v.process() != nil })
	v.Cancel(context.Background())
	select {
	case err := <-started:
		if !errors.Is(err, errCancelled) {
			t.Errorf("got %v", err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Start went on after Cancel")
	}
}

func TestCancelKeepsAWarmProcessThatIsNotRecording(t *testing.T) {
	v := newVoice(t)
	dictate(t, v)
	warm := v.process()
	v.Cancel(context.Background())
	if v.process() != warm || v.stateNow() != ready {
		t.Error("Cancel ended a warm process")
	}
}

func TestHiddenClaudeReachesTheSoundServerTheLoginEnvLeftOut(t *testing.T) {
	login := []string{"HOME=/home/u", "DISPLAY=:1"}
	own := []string{"XDG_RUNTIME_DIR=/run/user/7", "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/7/bus", "DISPLAY=:0", "EDITOR=vim"}
	got := strings.Join(audioSession(login, own), " ")
	if got != "XDG_RUNTIME_DIR=/run/user/7 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/7/bus" {
		t.Errorf("got %q", got)
	}
}

func TestStartWhoseCallerLeftWhileClaudeSpawnedDoesNotBlockTheNext(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=next")
	gone, cancel := context.WithCancel(context.Background())
	cancel()
	if err := v.Start(gone); !errors.Is(err, errCancelled) {
		t.Fatalf("Start with its caller gone = %v, want errCancelled", err)
	}
	if got := dictate(t, v); got != "next" {
		t.Fatalf("next dictation = %q", got)
	}
}

func TestClaudeExitingWhileStartWaitsSaysItStopped(t *testing.T) {
	v := newVoice(t, fakeVar+"=crash")
	if err := v.Start(context.Background()); !errors.Is(err, errExited) {
		t.Fatalf("Start = %v, want errExited", err)
	}
}

func TestWordsThatReadLikeACliErrorAreStillTheTranscript(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=No speech detected")
	if got := dictate(t, v); got != "No speech detected" {
		t.Fatalf("transcript = %q", got)
	}
}

func TestHeardGrowsWithTheWordsWhileListeningAndEmptiesAfter(t *testing.T) {
	v := newVoice(t, "ZOES_FAKE_TRANSCRIPT=old words|fix the build now", "ZOES_FAKE_WORD_MS=100")
	dictate(t, v)
	ctx := context.Background()
	if err := v.Start(ctx); err != nil {
		t.Fatal(err)
	}
	var seen []string
	eventually(t, "every word heard", func() bool {
		h := v.Heard()
		if !strings.HasPrefix("fix the build now", h) {
			t.Fatalf("heard %q, not what is being said", h)
		}
		if len(seen) == 0 || seen[len(seen)-1] != h {
			seen = append(seen, h)
		}
		return h == "fix the build now"
	})
	if len(seen) < 3 {
		t.Errorf("heard %q, want the words to come in as they are said", seen)
	}
	if text, err := v.Stop(ctx); err != nil || text != "fix the build now" {
		t.Fatalf("stop: %q %v", text, err)
	}
	if h := v.Heard(); h != "" {
		t.Errorf("heard %q after the stop", h)
	}
}

func TestHeardReadsThePromptBoxAndItsWrappedRowsOnly(t *testing.T) {
	screen := strings.Join([]string{
		" ▐▛███▛█   Claude Code v2.1.353",
		"❯ please fix the build and then run all",
		"  the tests again▅",
		strings.Repeat("─", 40),
		"  ⏸ manual mode on · ? for shortcuts      listening…",
	}, "\n")
	if got := heard(screen); got != "please fix the build and then run all the tests again" {
		t.Errorf("got %q", got)
	}
	if got := heard("❯ ▁\n" + strings.Repeat("─", 40) + "\n  listening…"); got != "" {
		t.Errorf("an empty box heard %q", got)
	}
}
