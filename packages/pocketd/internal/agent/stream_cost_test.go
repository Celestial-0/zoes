package agent

import (
	"fmt"
	"strings"
	"testing"

	"pocketd/internal/hub"
	"pocketd/internal/timeline"
)

// Measures Agent.Record, including the actual draft queue and final flush.
// A completed message keeps its published text; no network or provider runs.
func BenchmarkStreamCost(b *testing.B) {
	for _, size := range []int{2048, 8192, 32768, 131072} {
		for _, step := range []int{32, 128} {
			b.Run(fmt.Sprintf("bytes=%d/step=%d", size, step), func(b *testing.B) {
				a := NewRegistry(hub.New()).Add("bench", "/tmp", "claude", nil)
				e := timeline.Event{Kind: "assistant_draft", Draft: "one", Text: strings.Repeat("a", step)}
				b.ReportAllocs()
				for b.Loop() {
					a.Timeline.Clear()
					for offset := 0; offset < size; offset += step {
						a.Record(e)
					}
					a.mu.Lock()
					a.flushDrafts()
					a.mu.Unlock()
					_, maxSeq := a.Timeline.State()
					got, ok := a.Timeline.Item(maxSeq)
					if !ok || len(got.Text) != size {
						b.Fatal("missing output")
					}
				}
			})
		}
	}
}
