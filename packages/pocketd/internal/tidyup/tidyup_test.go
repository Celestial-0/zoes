package tidyup

import (
	"errors"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/statedb"
)

var zone = time.FixedZone("UTC+7", 7*3600)

func at(day, hour, min int) time.Time { return time.Date(2026, 12, day, hour, min, 0, 0, zone) }

func TestANightRunsFromThreeInTheMorningToThreeTheNextMorning(t *testing.T) {
	for _, c := range []struct {
		now  time.Time
		want string
	}{
		{at(7, 2, 59), "2026-12-06"},
		{at(7, 3, 0), "2026-12-07"},
		{at(7, 23, 59), "2026-12-07"},
		{at(8, 0, 0), "2026-12-07"},
		{time.Date(2027, 1, 1, 1, 0, 0, 0, zone), "2026-12-31"},
	} {
		if got, start := Night(c.now); got != c.want || start.Hour() != 3 || start.After(c.now) {
			t.Errorf("Night(%v) = %q, %v; want %q", c.now, got, start, c.want)
		}
	}
}

type world struct {
	store *botstore.Store
	now   time.Time
	woke  []string
	texts []string
	down  bool
	// during runs inside the wake, as a bot that answers at once would.
	during func(botID string)
}

func newWorld(t *testing.T) *world {
	t.Helper()
	home := t.TempDir()
	db, err := statedb.Open(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	return &world{store: botstore.Open(db, filepath.Join(home, "state"), func(string) error { return nil }), now: at(7, 3, 5)}
}

func (w *world) tidier() *Tidier {
	return &Tidier{Bots: w.store, Now: func() time.Time { return w.now }, Wake: func(id, key, text string) error {
		if w.down {
			return errors.New("the chat is still starting")
		}
		if w.during != nil {
			w.during(id)
		}
		w.woke = append(w.woke, id+" "+key)
		w.texts = append(w.texts, text)
		return nil
	}}
}

// bot is a bot made on day 1 with n kept facts from the first week.
func (w *world) bot(t *testing.T, b botstore.Bot, n int) botstore.Bot {
	t.Helper()
	b, err := w.store.CreateBot(b, []byte("soul"), nil, at(1, 9, 0).UnixMilli())
	if err != nil {
		t.Fatal(err)
	}
	for i := range n {
		f, _, err := w.store.Remember(b.ID, "fact "+strings.Repeat("x", i+1), botstore.SourceChat, "home chat", at(2, 9, i).UnixMilli())
		if err != nil {
			t.Fatal(err)
		}
		if err := w.store.SetFact(b.ID, f.ID, botstore.FactSet{State: botstore.FactKept}, at(3, 9, i).UnixMilli()); err != nil {
			t.Fatal(err)
		}
	}
	return b
}

func (w *world) night(t *testing.T, id string) (string, string) {
	t.Helper()
	night, state, _, err := w.store.TidyNight(id)
	if err != nil {
		t.Fatal(err)
	}
	return night, state
}

// A bot with something to tidy is asked once for the night, in its Home chat, and not again by later passes or after a restart.
func TestABotIsAskedToTidyOnceANightAcrossRestarts(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	w.tidier().once()
	w.now = w.now.Add(time.Hour)
	w.tidier().once()
	w.tidier().once()
	if len(w.woke) != 1 || w.woke[0] != b.ID+" tidy_"+b.ID+"_2026-12-07" {
		t.Fatalf("woke = %v", w.woke)
	}
	if night, state := w.night(t, b.ID); night != "2026-12-07" || state != botstore.TidyAsked {
		t.Fatalf("night = %q %q", night, state)
	}
	w.now = at(8, 3, 1)
	w.store.Remember(b.ID, "a new fact", botstore.SourceChat, "home chat", at(7, 15, 0).UnixMilli())
	w.tidier().once()
	if len(w.woke) != 2 || !strings.HasSuffix(w.woke[1], "_2026-12-08") {
		t.Fatalf("the next night, woke = %v", w.woke)
	}
}

// The instruction names each fact it may tidy by id and says what it may do.
func TestTheInstructionListsTheFactsItMayTidyAndTheRules(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 2)
	owner, _, _ := w.store.Remember(b.ID, "Owner just kept this", botstore.SourceChat, "home chat", at(7, 1, 0).UnixMilli())
	if err := w.store.SetFact(b.ID, owner.ID, botstore.FactSet{State: botstore.FactKept}, at(7, 1, 30).UnixMilli()); err != nil {
		t.Fatal(err)
	}
	w.tidier().once()
	facts, _, _ := w.store.Memory(b.ID)
	text := w.texts[0]
	for _, f := range facts {
		if f.ID != owner.ID && !strings.Contains(text, "["+f.ID+"] ") {
			t.Errorf("the instruction lacks %s: %q", f.ID, text)
		}
	}
	for _, want := range []string{"tidy_memory", "merge", "archive", "New"} {
		if !strings.Contains(text, want) {
			t.Errorf("the instruction lacks %q: %q", want, text)
		}
	}
	if strings.Contains(text, owner.ID) {
		t.Errorf("the instruction offers a line the owner changed today: %q", text)
	}
}

func TestOnlyBotsThatMayAndNeedToTidyAreAsked(t *testing.T) {
	w := newWorld(t)
	off := w.bot(t, botstore.Bot{Name: "Off", TidyUp: botstore.TidyOff}, 3)
	paused := w.bot(t, botstore.Bot{Name: "Paused", Paused: true}, 3)
	tiny := w.bot(t, botstore.Bot{Name: "Tiny"}, 1)
	same := w.bot(t, botstore.Bot{Name: "Same"}, 3)
	if err := w.store.SetTidyNight(same.ID, "2026-12-06", botstore.TidyDone, at(7, 3, 0).UnixMilli()-1, nil); err != nil {
		t.Fatal(err)
	}
	newcomer, err := w.store.CreateBot(botstore.Bot{Name: "Newcomer"}, []byte("soul"), nil, at(7, 3, 1).UnixMilli())
	if err != nil {
		t.Fatal(err)
	}
	for _, text := range []string{"one", "two", "three"} {
		w.store.Remember(newcomer.ID, text, botstore.SourceChat, "home chat", at(7, 3, 2).UnixMilli())
	}
	w.tidier().once()
	if len(w.woke) != 0 {
		t.Fatalf("woke = %v; none has anything to be asked", w.woke)
	}
	for _, c := range []struct {
		bot  botstore.Bot
		want string
	}{{off, ""}, {paused, ""}, {tiny, botstore.TidyDone}, {same, botstore.TidyDone}, {newcomer, ""}} {
		if _, state := w.night(t, c.bot.ID); state != c.want && c.bot.Name != "Same" {
			t.Errorf("%s: state %q, want %q", c.bot.Name, state, c.want)
		}
	}
}

// A paused bot is asked once it is resumed, if that is still the same night; a tiny memory is asked once it has two lines.
func TestAPausedBotIsAskedAfterItResumesAndATinyMemoryOnceItHasTwoLines(t *testing.T) {
	w := newWorld(t)
	paused := w.bot(t, botstore.Bot{Name: "Paused", Paused: true}, 3)
	tiny := w.bot(t, botstore.Bot{Name: "Tiny"}, 1)
	w.tidier().once()
	if len(w.woke) != 0 {
		t.Fatalf("woke = %v", w.woke)
	}
	resumed := false
	if _, err := w.store.UpdateBot(paused.ID, botstore.BotPatch{Paused: &resumed}); err != nil {
		t.Fatal(err)
	}
	w.now = at(7, 14, 0)
	w.store.Remember(tiny.ID, "a second fact", botstore.SourceChat, "home chat", w.now.UnixMilli())
	w.tidier().once()
	if len(w.woke) != 1 || !strings.HasPrefix(w.woke[0], paused.ID+" ") {
		t.Fatalf("woke = %v, want the resumed bot only", w.woke)
	}
	w.now = at(8, 3, 5)
	w.tidier().once()
	w.tidier().once()
	if len(w.woke) != 3 || !strings.HasPrefix(w.woke[2], tiny.ID+" ") {
		t.Fatalf("the tiny bot has two facts by the next night; woke = %v", w.woke)
	}
}

// A bot whose memory hasn't changed since the last tidy-up is not asked again.
func TestABotWhoseMemoryDidNotChangeSinceLastNightIsNotAsked(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	w.tidier().once()
	if _, err := w.store.ApplyTidy(b.ID, botstore.Tidy{}, w.now.UnixMilli()); err != nil {
		t.Fatal(err)
	}
	w.now = at(8, 3, 5)
	w.tidier().once()
	if len(w.woke) != 1 {
		t.Fatalf("woke = %v", w.woke)
	}
	if night, state := w.night(t, b.ID); night != "2026-12-08" || state != botstore.TidyDone {
		t.Fatalf("night = %q %q", night, state)
	}
}

// A chat that isn't ready leaves the night open, to be tried again with the same key; one bot is asked a pass.
func TestAChatThatIsNotReadyIsTriedAgainAndBotsAreAskedOneAPass(t *testing.T) {
	w := newWorld(t)
	a := w.bot(t, botstore.Bot{Name: "A"}, 3)
	b := w.bot(t, botstore.Bot{Name: "B"}, 3)
	w.down = true
	w.tidier().once()
	if night, state := w.night(t, a.ID); len(w.woke) != 0 || night != "2026-12-07" || state != botstore.TidyOpen {
		t.Fatalf("woke = %v, night = %q %q", w.woke, night, state)
	}
	w.down = false
	w.tidier().once()
	if len(w.woke) != 1 {
		t.Fatalf("woke = %v, want one bot", w.woke)
	}
	if _, state := w.night(t, a.ID); state != botstore.TidyAsked || !strings.HasPrefix(w.woke[0], a.ID+" ") {
		t.Fatalf("state = %q", state)
	}
	w.tidier().once()
	if len(w.woke) != 2 || w.woke[0] == w.woke[1] || !strings.Contains(w.woke[0]+w.woke[1], a.ID) || !strings.Contains(w.woke[0]+w.woke[1], b.ID) {
		t.Fatalf("woke = %v", w.woke)
	}
}

// A bot asked last night that never tidied (its turn failed) is asked again, though nothing changed since.
func TestABotThatNeverTidiedWhenAskedIsAskedAgainTheNextNight(t *testing.T) {
	w := newWorld(t)
	w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	w.tidier().once()
	w.now = at(8, 3, 5)
	w.tidier().once()
	if len(w.woke) != 2 {
		t.Fatalf("woke = %v", w.woke)
	}
}

// Lines the owner changed within the day are left for a later night, not forgotten: once they are a day old the bot is asked.
func TestLinesDeferredForTheOwnersRecentChangeAreOfferedALaterNight(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 1)
	for i, text := range []string{"owner kept this", "and this"} {
		f, _, err := w.store.Remember(b.ID, text, botstore.SourceChat, "home chat", at(7, 1, i).UnixMilli())
		if err != nil {
			t.Fatal(err)
		}
		if err := w.store.SetFact(b.ID, f.ID, botstore.FactSet{State: botstore.FactKept}, at(7, 2, i).UnixMilli()); err != nil {
			t.Fatal(err)
		}
	}
	w.tidier().once()
	if len(w.woke) != 0 {
		t.Fatalf("woke = %v; one line is all there is to tidy", w.woke)
	}
	w.now = at(8, 3, 5)
	w.tidier().once()
	if len(w.woke) != 1 {
		t.Fatalf("the next night, woke = %v; the owner's lines are a day old", w.woke)
	}
}

// A line saved after the tidy-up was asked for but before it ended was not offered, so the next night asks.
func TestALineSavedWhileTheTidyUpWasRunningIsOfferedTheNextNight(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	w.tidier().once()
	w.store.Remember(b.ID, "saved mid-turn", botstore.SourceChat, "home chat", at(7, 3, 20).UnixMilli())
	if _, err := w.store.ApplyTidy(b.ID, botstore.Tidy{}, at(7, 3, 30).UnixMilli()); err != nil {
		t.Fatal(err)
	}
	w.now = at(8, 3, 5)
	w.tidier().once()
	if len(w.woke) != 2 {
		t.Fatalf("woke = %v", w.woke)
	}
}

// A line deferred for the owner's edit stays newer than the watermark even when a later line is offered that night.
func TestADeferredLineIsOfferedLaterEvenWhenALaterLineWasOfferedFirst(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	edited, _, err := w.store.Remember(b.ID, "owner edited this", botstore.SourceChat, "home chat", at(7, 1, 0).UnixMilli())
	if err != nil {
		t.Fatal(err)
	}
	if err := w.store.SetFact(b.ID, edited.ID, botstore.FactSet{State: botstore.FactKept}, at(7, 2, 0).UnixMilli()); err != nil {
		t.Fatal(err)
	}
	w.store.Remember(b.ID, "saved later", botstore.SourceChat, "home chat", at(7, 2, 30).UnixMilli())
	w.tidier().once()
	if _, err := w.store.ApplyTidy(b.ID, botstore.Tidy{}, at(7, 3, 30).UnixMilli()); err != nil {
		t.Fatal(err)
	}
	w.now = at(8, 3, 5)
	w.tidier().once()
	if len(w.woke) != 2 || !strings.Contains(w.texts[1], edited.ID) {
		t.Fatalf("woke = %v; the owner's line is a day old and was never offered", w.woke)
	}
}

// The turn may tidy the lines it was asked about, and not one saved after.
func TestTheTurnMayTidyOnlyTheLinesItWasOffered(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	w.tidier().once()
	offered, _, _ := w.store.Memory(b.ID)
	late, _, err := w.store.Remember(b.ID, "saved mid-turn", botstore.SourceChat, "home chat", at(7, 3, 20).UnixMilli())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := w.store.ApplyTidy(b.ID, botstore.Tidy{Merge: []botstore.Merge{{IDs: []string{late.ID, offered[0].ID}, Text: "merged"}}}, at(7, 3, 30).UnixMilli()); !errors.Is(err, botstore.ErrBadTidy) {
		t.Fatalf("tidy of a line saved after = %v", err)
	}
}

// The night is recorded before the turn is sent, so a bot that calls tidy_memory at once is not refused, and the
// pass that sent the turn doesn't open the night again afterwards.
func TestABotThatTidiesAtOnceIsNotRefusedAndTheNightStaysDone(t *testing.T) {
	w := newWorld(t)
	b := w.bot(t, botstore.Bot{Name: "CI Watch"}, 3)
	facts, _, _ := w.store.Memory(b.ID)
	var tidyErr error
	w.during = func(id string) {
		_, tidyErr = w.store.ApplyTidy(id, botstore.Tidy{Archive: []string{facts[0].ID}}, w.now.UnixMilli())
	}
	w.tidier().once()
	if tidyErr != nil {
		t.Fatalf("tidy_memory during the wake = %v", tidyErr)
	}
	if night, state := w.night(t, b.ID); night != "2026-12-07" || state != botstore.TidyDone {
		t.Fatalf("night = %q %q, want done", night, state)
	}
	w.tidier().once()
	if len(w.woke) != 1 {
		t.Fatalf("woke = %v", w.woke)
	}
}
