package botstore

import (
	"errors"
	"maps"
	"testing"
)

func TestADismissalIsKeptOncePerSuggestionAndOnlyForAKnownBot(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Lead"})
	for range 2 {
		if err := f.s.DismissSuggestion(b.ID, "worker:t1"); err != nil {
			t.Fatal(err)
		}
	}
	got, err := f.s.DismissedSuggestions(b.ID)
	if err != nil || !maps.Equal(got, map[string]bool{"worker:t1": true}) {
		t.Fatalf("dismissed = %v, %v", got, err)
	}
	if err := f.s.DismissSuggestion("nobody", "worker:t1"); !errors.Is(err, ErrUnknown) {
		t.Fatalf("unknown bot: %v", err)
	}
}

func TestReviewsIsOffUntilTheOwnerTurnsItOn(t *testing.T) {
	f := newStore(t)
	b := f.bot(t, Bot{Name: "Lead"})
	if b.Reviews {
		t.Fatal("a new bot reviews")
	}
	on := true
	if _, err := f.s.UpdateBot(b.ID, BotPatch{Reviews: &on}); err != nil {
		t.Fatal(err)
	}
	if got, _ := f.s.Bot(b.ID); !got.Reviews {
		t.Fatal("reviews stayed off")
	}
}
