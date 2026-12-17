package orch

import (
	"fmt"
	"reflect"
	"strings"
	"testing"
	"time"

	"pocketd/internal/proto"
)

func TestLinksInProseAndMarkdownLoseThePunctuationAroundThem(t *testing.T) {
	got := linksIn("See [the page](https://a.dev/x), https://en.wikipedia.org/wiki/Go_(game). And **https://b.dev/y?z=1**! Again https://a.dev/x; http:// alone")
	if want := []string{"https://a.dev/x", "https://en.wikipedia.org/wiki/Go_(game)", "https://b.dev/y?z=1"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("links = %q", got)
	}
}

func TestLinksBesideEachOtherInMarkdownStaySeparate(t *testing.T) {
	got := linksIn("[a](https://x.dev)[b](https://y.dev) [https://z.dev](https://w.dev/a_(b)).")
	if want := []string{"https://x.dev", "https://y.dev", "https://z.dev", "https://w.dev/a_(b)"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("links = %q", got)
	}
}

func TestFindingLinksTakesTimeInStepWithTheText(t *testing.T) {
	start := time.Now()
	for _, text := range []string{strings.Repeat("[a](https://x.dev)", 20000), "https://x.dev" + strings.Repeat(")", 400000), "https://x.dev/" + strings.Repeat("(", 400000)} {
		if got := linksIn(text); len(got) != 1 {
			t.Fatalf("%d links", len(got))
		}
	}
	var apart strings.Builder
	for i := range 40000 {
		fmt.Fprintf(&apart, "https://x.dev/%d ", i)
	}
	if got := linksIn(apart.String()); len(got) != 40000 {
		t.Fatalf("%d links", len(got))
	}
	if took := time.Since(start); took > time.Second {
		t.Fatalf("took %v", took)
	}
}

func library(t *testing.T, s *Store, q LibraryQuery) ([]string, []proto.LibraryEntry, bool) {
	t.Helper()
	q.Bot = "bot_a"
	if q.Limit == 0 {
		q.Limit = 50
	}
	entries, more, err := s.Library(q)
	if err != nil {
		t.Fatal(err)
	}
	var titles []string
	for _, e := range entries {
		titles = append(titles, e.Title)
	}
	return titles, entries, more
}

func TestTheLibraryHoldsWhatAHomeChatSaidBeforeAndAfterItWasTheBots(t *testing.T) {
	s := openTest(t)
	k := NewSink(s)
	defer k.Close()
	k.Item("h1", 1, proto.Item{ID: "i1", Seq: 1, Ts: 1, Kind: "user", Text: "look at https://old.dev/page"})
	k.Item("h1", 1, proto.Item{ID: "i2", Seq: 2, Ts: 2, Kind: "user", Origin: OriginWake, Text: "https://nobody.said/this"})
	k.Item("other", 1, proto.Item{ID: "i1", Seq: 1, Ts: 1, Kind: "user", Text: "https://elsewhere.dev"})
	k.Flush()
	if err := s.MarkHome("h1", "bot_a", 1); err != nil {
		t.Fatal(err)
	}
	k.Item("h1", 1, proto.Item{ID: "i3", Seq: 3, Ts: 3, Kind: "assistant", Text: "Streaming https://half"})
	k.Item("h1", 1, proto.Item{ID: "i3", Seq: 3, Ts: 3, Kind: "assistant", Text: "Streaming https://whole.dev/ done"})
	k.Item("h1", 1, proto.Item{ID: "i4", Seq: 4, Ts: 4, Kind: "user", Text: "and these", Files: []proto.ItemFile{{FileID: "f1", Name: "chart.png", Kind: proto.FileImage}, {FileID: "f2", Name: "data.csv", Kind: proto.FileOther}}})
	k.Flush()
	pinned := proto.Item{ID: "i3", Ts: 3, Text: "\n  Streaming   done\nmore"}
	if err := s.PinItem("h1", pinned, true); err != nil {
		t.Fatal(err)
	}

	for _, c := range []struct {
		q    LibraryQuery
		want []string
	}{
		{LibraryQuery{Filter: proto.LibraryAll}, []string{"data.csv", "chart.png", "Streaming done", "whole.dev", "old.dev/page"}},
		{LibraryQuery{Filter: proto.LibraryLinks, Oldest: true}, []string{"old.dev/page", "whole.dev"}},
		{LibraryQuery{Filter: proto.LibraryImages}, []string{"chart.png"}},
		{LibraryQuery{Filter: proto.LibraryFiles}, []string{"data.csv"}},
		{LibraryQuery{Filter: proto.LibraryAll, Query: "WHOLE"}, []string{"whole.dev"}},
		{LibraryQuery{Filter: proto.LibraryAll, Query: "%"}, nil},
	} {
		if got, _, _ := library(t, s, c.q); !reflect.DeepEqual(got, c.want) {
			t.Errorf("%+v = %q, want %q", c.q, got, c.want)
		}
	}

	if err := s.PinItem("h1", pinned, false); err != nil {
		t.Fatal(err)
	}
	var paged []string
	q := LibraryQuery{Filter: proto.LibraryAll, Limit: 3}
	for more := true; more; {
		var titles []string
		var entries []proto.LibraryEntry
		titles, entries, more = library(t, s, q)
		paged, q.After = append(paged, titles...), entries[len(entries)-1].ID
	}
	if want := []string{"data.csv", "chart.png", "whole.dev", "old.dev/page"}; !reflect.DeepEqual(paged, want) {
		t.Fatalf("pages = %q", paged)
	}
}

func TestALibraryPageGoesOnWhileItsLastMessageStreams(t *testing.T) {
	s := openTest(t)
	execAll(t, s, `INSERT INTO sessions (id, created_at, bot_id) VALUES ('h1', 1, 'bot_a')`)
	put := func(id string, ts int64, text string) {
		if err := s.Tx(func(tx *Tx) error {
			return putLibrary(tx, "h1", proto.Item{ID: id, Ts: ts, Kind: "assistant", Text: text})
		}); err != nil {
			t.Fatal(err)
		}
	}
	put("i1", 1, "https://old.dev")
	put("i2", 2, "https://new.dev and")
	_, first, _ := library(t, s, LibraryQuery{Filter: proto.LibraryAll, Limit: 1})
	put("i2", 2, "https://new.dev and more")
	if got, _, _ := library(t, s, LibraryQuery{Filter: proto.LibraryAll, After: first[0].ID}); !reflect.DeepEqual(got, []string{"old.dev"}) {
		t.Fatalf("next page = %q", got)
	}
}

func TestFillingTheLibraryReadsTheHomeChatsFromBeforeItOnce(t *testing.T) {
	s := openTest(t)
	execAll(t, s,
		`INSERT INTO sessions (id, created_at, bot_id) VALUES ('h1', 1, 'bot_a')`,
		`INSERT INTO items (session_id, item_id, seq, epoch, kind, body, ts) VALUES ('h1', 'i1', 1, 1, 'assistant', '{"kind":"assistant","id":"i1","seq":1,"ts":1,"text":"https://old.dev"}', 1)`)
	for range 2 {
		if err := s.FillLibrary(); err != nil {
			t.Fatal(err)
		}
	}
	if got, _, _ := library(t, s, LibraryQuery{Filter: proto.LibraryAll}); !reflect.DeepEqual(got, []string{"old.dev"}) {
		t.Fatalf("library = %q", got)
	}
}

func TestALibrarySearchOfAChatOf5000ItemsAnswersInUnder50ms(t *testing.T) {
	s := openTest(t)
	execAll(t, s, `INSERT INTO sessions (id, created_at, bot_id) VALUES ('h1', 1, 'bot_a')`)
	if err := s.Tx(func(tx *Tx) error {
		for i := range 5000 {
			it := proto.Item{ID: fmt.Sprintf("i%d", i), Ts: int64(i), Kind: "assistant", Text: fmt.Sprintf("https://example.com/page/%d", i)}
			if err := putLibrary(tx, "h1", it); err != nil {
				return err
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	best := time.Hour
	for range 5 {
		start := time.Now()
		got, _, _ := library(t, s, LibraryQuery{Filter: proto.LibraryLinks, Query: "page/42"})
		best = min(best, time.Since(start))
		if len(got) != 50 {
			t.Fatalf("found %d", len(got))
		}
	}
	if best > 50*time.Millisecond {
		t.Fatalf("a search took %v", best)
	}
}

func TestANoteTravelsInAMessagesRefs(t *testing.T) {
	n := Note{ReplyTo: &proto.ReplyTo{AgentID: "a1", ItemID: "i1", Snippet: "hi"}, Files: []proto.ItemFile{{FileID: "f1", Name: "a.png", Kind: proto.FileImage}}}
	if got, ok := NoteOf(append([]string{"task-1"}, n.Refs()...)); !ok || !reflect.DeepEqual(got, n) {
		t.Fatalf("note = %+v, %v", got, ok)
	}
	if _, ok := NoteOf([]string{"task-1"}); ok || (Note{}).Refs() != nil {
		t.Fatal("a message without a note has one")
	}
}

func TestAReplySentAgainIsTheSameCommandWhileWhatItAnswersStreams(t *testing.T) {
	send := func(item, snippet string) string {
		n := Note{ReplyTo: &proto.ReplyTo{AgentID: "a1", ItemID: item, Snippet: snippet}}
		return specHash(NewCommand("p1", CmdMessageSend, "a2", SendPayload{Text: "why", Refs: n.Refs()}))
	}
	if send("i1", "I'd") != send("i1", "I'd drop it") {
		t.Fatal("a longer snippet made it another command")
	}
	if send("i1", "I'd") == send("i2", "I'd") {
		t.Fatal("a reply to another item is the same command")
	}
}
