//go:build unix

package daemon

import (
	"testing"

	"pocketd/internal/state"
)

// The SessionStart hook may get to the new presence before attach has
// started following the saved transcript. The shared chat already contains
// that history. Only lines written after SessionStart should be appended.
func TestContextReturnBeforeClaudeTranscriptAttach(t *testing.T) {
	d := newDaemon(t)
	pr := chatIn(t, d)
	path := transcript(t, "already reviewed")
	id := pr.t.Info().ID
	d.mu.Lock()
	d.restoring = map[string]*hint{id: {a: pr.a, pr: pr, moved: true, saved: state.Terminal{
		TerminalID: id, Provider: "claude", SwitchingProvider: true, ConversationID: "original", TranscriptPath: path,
	}}}
	d.mu.Unlock()
	d.sessionStart(pr, hookInput{SessionID: "original", TranscriptPath: path, Source: "resume"})
	appendLine(t, path, userLine("new message"))
	eventually(t, "new prompt", func() bool {
		items, _ := pr.a.Timeline.Page(0, 10)
		return len(items) > 0 && items[len(items)-1].Text == "new message"
	})
	items, _ := pr.a.Timeline.Page(0, 10)
	if len(items) != 1 {
		t.Fatalf("replayed old context on return: %d items", len(items))
	}
}
