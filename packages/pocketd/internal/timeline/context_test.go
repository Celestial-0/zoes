package timeline

import (
	"strings"
	"testing"
	"unicode/utf8"

	"pocketd/internal/proto"
)

func TestContextPrioritiesAndBoundaries(t *testing.T) {
	tl := New()
	tl.Load([]proto.Item{
		{Seq: 1, Kind: "user", Text: "Only fix the parser"},
		{Seq: 2, Kind: "thinking", Text: "private"},
		{Seq: 3, Kind: "user", Text: "private", Origin: "wake"},
		{Seq: 4, Kind: "assistant", Text: "private", ParentToolUseID: "nested"},
		{Seq: 5, Kind: "tool", Call: &proto.ToolCall{Detail: proto.ToolDetail{Path: "parse.go", Command: "private"}, Status: "ok"}},
		{Seq: 6, Kind: "assistant", Text: "API_KEY=ABC123\nKeep tests"},
		{Seq: 7, Kind: "user", Text: "Proceed"},
		{Seq: 8, Kind: "assistant", Text: strings.Repeat("ç", 4096)},
	})
	p, n := tl.Context(0, 360)
	if n != 8 || p.Clipped != 1 || !utf8.ValidString(p.Context) || len(p.Context) > 360 {
		t.Fatalf("%d %+v", n, p)
	}
	for _, want := range []string{"Only fix the parser", "parse.go", "Keep tests", "Proceed", "[truncated]", "[redacted]"} {
		if !strings.Contains(p.Context, want) {
			t.Fatalf("missing %s in %s", want, p.Context)
		}
	}
	if strings.Contains(p.Context, "ABC123") || strings.Contains(p.Context, "private") {
		t.Fatal(p)
	}
	delta, _ := tl.Context(6, 64000)
	if delta.Included != 2 || !strings.HasPrefix(delta.Context, "User: Proceed\n\nAssistant: ç") {
		t.Fatal(delta)
	}
}

func TestBoundedContextKeepsTheInitialRequestAndLatestExchange(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "first"}, 1)
	for i := range 100 {
		tl.Apply(Event{Kind: "user", Text: strings.Repeat("x", 100)}, int64(i+2))
	}
	tl.Apply(Event{Kind: "user", Text: "last"}, 104)
	tl.Apply(Event{Kind: "assistant_text", Text: "final"}, 105)
	p, _ := tl.Context(0, 500)
	if !strings.HasPrefix(p.Context, "User: first") || !strings.HasSuffix(p.Context, "User: last\n\nAssistant: final") || len(p.Context) > 500 || p.Omitted < 90 {
		t.Fatal(p)
	}
}

func BenchmarkContext(b *testing.B) {
	tl := New()
	for i := range 10000 {
		tl.Apply(Event{Kind: "user", Text: strings.Repeat("text ", 160)}, int64(i))
	}
	b.ResetTimer()
	for b.Loop() {
		tl.Context(0, 64000)
	}
}

// Alternate two equivalent ranges to measure construction separately from
// looking up the preview again on send. All item IDs are positive.
func BenchmarkHandoffPreview(b *testing.B) {
	for _, tc := range []struct {
		name string
		n    int
	}{{"short", 12}, {"mixed", 500}, {"long", 10000}} {
		tl := New()
		items := make([]proto.Item, tc.n)
		for i := range items {
			it := proto.Item{Seq: int64(i + 1), Kind: "assistant", Text: strings.Repeat("Ajuste em src/main.go: a validação está pronta. Confira o teste e a saída do build. ", 9)}
			switch i % 10 {
			case 0, 6:
				it.Kind = "user"
				it.Text = "Preserve a compatibilidade e mantenha os testes atuais."
			case 1, 5:
				it.Kind = "tool"
				it.Call = &proto.ToolCall{Status: "ok", Detail: proto.ToolDetail{Path: "packages/pocketd/internal/timeline/context.go"}}
			case 2:
				it.Kind = "thinking"
			case 3:
				it.Text = "Exemplo para revisão\nAPI_KEY=synthetic-test-value\nSem erros."
			case 4:
				it.Kind = "result"
			}
			items[i] = it
		}
		tl.Load(items)
		b.Run(tc.name+"/build", func(b *testing.B) {
			b.ReportAllocs()
			var after int64
			for b.Loop() {
				tl.Context(after, 64000)
				after = -1 - after
			}
		})
		b.Run(tc.name+"/repeat", func(b *testing.B) {
			tl.Context(0, 64000)
			b.ReportAllocs()
			for b.Loop() {
				tl.Context(0, 64000)
			}
		})
	}
}

func TestContextCacheTracksInputsAndInPlaceChanges(t *testing.T) {
	tl := New()
	tl.Apply(Event{Kind: "user", Text: "first"}, 1)
	tl.Apply(Event{Kind: "assistant_text", Text: "stream"}, 2)
	p, seq := tl.Context(0, 64000)
	p.Context = "edited on the client"
	again, _ := tl.Context(0, 64000)
	if again.Context != "User: first\n\nAssistant: stream" {
		t.Fatal(again)
	}
	tl.Apply(Event{Kind: "assistant_text", Text: "ing"}, 3)
	next, n := tl.Context(0, 64000)
	if n != seq || next.Context != again.Context+"ing" {
		t.Fatal(next, n)
	}
	if delta, _ := tl.Context(1, 64000); delta.Context != "Assistant: streaming" {
		t.Fatal(delta)
	}
	if small, _ := tl.Context(1, 8); small.Context != "" || small.Limit != 8 {
		t.Fatal(small)
	}
	tl.Context(0, 64000)
	tl.Cut(2)
	if cut, _ := tl.Context(0, 64000); cut.Context != "User: first" {
		t.Fatal(cut)
	}
	tl.Load([]proto.Item{{Kind: "user", Seq: 1, Text: "replaced"}})
	if reloaded, _ := tl.Context(0, 64000); reloaded.Context != "User: replaced" {
		t.Fatal(reloaded)
	}
	tl.Clear()
	if empty, _ := tl.Context(0, 64000); empty.Context != "" {
		t.Fatal(empty)
	}
}

func FuzzContextCredentialFilter(f *testing.F) {
	for _, s := range []string{"password = x", "API_KeY\" : x", "api-key'\f=x", "accessToken\t: x", "SeCrEt\n=x", "Authorization: x", "Bearer\ttoken", "sK-0123456789abcdef", "ſk-0123456789abcdef", "GHP_0123456789abcdef", "GitHub_PAT_0123456789abcdef", "-----BEGIN RSA PRIVATE KEY-----\nx", "ordinary text"} {
		f.Add(s)
	}
	f.Fuzz(func(t *testing.T, s string) {
		if !mayContainCredential(s) && credentials.MatchString(s) {
			t.Fatalf("missed a credential in %q", s)
		}
	})
}

func TestHandoffEpochFollowsTheBoundaryInsteadOfEveryCut(t *testing.T) {
	tl := New()
	tl.Load([]proto.Item{{Seq: 1, Kind: "user"}, {Seq: 2, Kind: "user", ContextChange: &proto.ContextChange{}}, {Seq: 3, Kind: "user"}})
	epoch := tl.HandoffEpoch()
	tl.Cut(3)
	if tl.HandoffEpoch() != epoch || tl.Resets() != 1 {
		t.Fatal("a cut after the handoff must reset clients but keep native history")
	}
	tl.Cut(2)
	if tl.HandoffEpoch() == epoch {
		t.Fatal("cutting the handoff must drop native history")
	}
	epoch = tl.HandoffEpoch()
	tl.Clear()
	tl.Cut(1)
	if tl.HandoffEpoch() == epoch {
		t.Fatal("a later cut must not undo a full clear")
	}
}
