package botstore

import (
	"reflect"
	"testing"
)

func TestMarksRoundTripAndTakingOneOffLeavesTheRest(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout"})
	for i, m := range []Mark{{AgentID: "a1", ItemID: "i1", Kind: MarkReact, Value: "👍"}, {AgentID: "a1", ItemID: "i1", Kind: MarkPin}, {AgentID: "a1", ItemID: "i1", Kind: MarkReact, Value: "👍"}} {
		m.At = int64(i + 1)
		if err := f.s.SetMark(b.ID, m, true); err != nil {
			t.Fatal(err)
		}
	}
	if both, err := f.s.Marks(b.ID); err != nil || len(both) != 2 {
		t.Fatalf("before the pin is taken off, marks = %+v, %v", both, err)
	}
	if err := f.s.SetMark(b.ID, Mark{AgentID: "a1", ItemID: "i1", Kind: MarkPin}, false); err != nil {
		t.Fatal(err)
	}
	got, err := f.s.Marks(b.ID)
	if want := []Mark{{AgentID: "a1", ItemID: "i1", Kind: MarkReact, Value: "👍", At: 1}}; err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("marks = %+v, %v", got, err)
	}
	for _, m := range []Mark{{AgentID: "a1", ItemID: "i1", Kind: MarkReact, Value: "🤡"}, {AgentID: "a1", ItemID: "i1", Kind: MarkPin, Value: "x"}, {Kind: MarkPin}} {
		if err := f.s.SetMark(b.ID, m, true); err == nil {
			t.Fatalf("%+v was taken", m)
		}
	}
}

func TestDeletingABotTakesItsProjectsCommandsAndMarks(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Scout", Projects: []string{"p1", "p2"}, Allow: []string{"make test"}})
	if err := f.s.SetMark(b.ID, Mark{AgentID: "a1", ItemID: "i1", Kind: MarkPin, At: 1}, true); err != nil {
		t.Fatal(err)
	}
	var pins int
	if err := f.db.QueryRow(`SELECT COUNT(*) FROM bot_marks`).Scan(&pins); err != nil || pins != 1 {
		t.Fatalf("before the delete, bot_marks holds %d rows, %v", pins, err)
	}
	if err := f.s.DeleteBot(b.ID); err != nil {
		t.Fatal(err)
	}
	for _, table := range []string{"bot_projects", "bot_allow", "bot_marks"} {
		var n int
		if err := f.db.QueryRow(`SELECT COUNT(*) FROM ` + table).Scan(&n); err != nil || n != 0 {
			t.Fatalf("%s holds %d rows, %v", table, n, err)
		}
	}
}
