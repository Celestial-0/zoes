package hub

import (
	"context"
	"testing"
	"time"
)

func TestPublishReachesEverySubscriber(t *testing.T) {
	h := New()
	a, _ := h.Subscribe()
	b, _ := h.Subscribe()
	h.Publish(map[string]int{"n": 1})
	for _, ch := range []<-chan []byte{a, b} {
		if got := string(<-ch); got != `{"n":1}` {
			t.Fatal(got)
		}
	}
}

func TestSlowSubscriberIsDropped(t *testing.T) {
	h := New()
	slow, _ := h.Subscribe()
	for range buffer + 1 {
		h.Publish(1)
	}
	n := 0
	for range slow {
		n++
	}
	if n != buffer {
		t.Fatalf("got %d then close, want %d", n, buffer)
	}
}

func TestUnsubscribeTwiceIsSafe(t *testing.T) {
	h := New()
	_, stop := h.Subscribe()
	stop()
	stop()
	h.Publish(1)
}

func TestASubagentsItemReachesOnlySubscribersThatTakeThem(t *testing.T) {
	h := New()
	plain, _ := h.Subscribe()
	subs, _ := h.SubscribeSubagents()
	h.PublishSubagent(1)
	h.Publish(2)
	if got := string(<-subs); got != "1" {
		t.Fatal(got)
	}
	if got := string(<-plain); got != "2" {
		t.Fatalf("plain subscriber got %s first", got)
	}
}

func TestDrainWaitsForASubscriberFarBehindUntilItCatchesUpOrItsPatienceIsSpent(t *testing.T) {
	h := New()
	ch, _ := h.Subscribe()
	for range buffer / 2 {
		h.Publish(1)
	}
	if d := h.Drain(t.Context(), time.Minute); d != 0 {
		t.Fatalf("waited %v for a subscriber half a buffer behind", d)
	}
	h.Publish(1)
	if d := h.Drain(t.Context(), 20*time.Millisecond); d < 20*time.Millisecond {
		t.Fatalf("waited only %v for one that doesn't read", d)
	}
	ended, end := context.WithCancel(t.Context())
	end()
	if d := h.Drain(ended, time.Minute); d > 10*time.Second {
		t.Fatalf("waited %v past the end", d)
	}
	time.AfterFunc(10*time.Millisecond, func() { <-ch })
	if d := h.Drain(t.Context(), time.Minute); d == 0 || d > 10*time.Second {
		t.Fatalf("waited %v for one that caught up", d)
	}
}

func TestASubscriberThatStoppedReadingCostsDrainItsPatienceOnce(t *testing.T) {
	h := New()
	h.Subscribe()
	reading, _ := h.Subscribe()
	for range buffer/2 + 1 {
		h.Publish(1)
		<-reading
	}
	if d := h.Drain(t.Context(), 20*time.Millisecond); d < 20*time.Millisecond {
		t.Fatalf("waited only %v for one that doesn't read", d)
	}
	if d := h.Drain(t.Context(), 20*time.Millisecond); d != 0 {
		t.Fatalf("waited %v more for one whose patience was spent", d)
	}
	for range buffer/2 + 1 {
		h.Publish(1)
	}
	time.AfterFunc(10*time.Millisecond, func() { <-reading })
	if d := h.Drain(t.Context(), time.Minute); d == 0 || d > 10*time.Second {
		t.Fatalf("waited %v for the one that reads, beside one that stopped", d)
	}
}

func TestASubscriberThatReadsTooSlowlySpendsItsPatienceToo(t *testing.T) {
	h := New()
	ch, _ := h.Subscribe()
	for range buffer / 2 {
		h.Publish(1)
	}
	// Reads so slowly that Drain has to wait for every item.
	go func() {
		for t.Context().Err() == nil {
			if len(ch) > buffer/2 {
				<-ch
			}
			time.Sleep(100 * time.Microsecond)
		}
	}()
	var waited time.Duration
	for range 400 {
		h.Publish(1)
		waited += h.Drain(t.Context(), 20*time.Millisecond)
	}
	if waited < 20*time.Millisecond || waited > 100*time.Millisecond {
		t.Fatalf("waited %v in all for one with 20ms of patience", waited)
	}
}

func TestDrainsThatWaitAtOnceSpendASubscribersPatienceOnce(t *testing.T) {
	h := New()
	h.Subscribe()
	for range buffer/2 + 1 {
		h.Publish(1)
	}
	waited := make(chan time.Duration)
	for range 4 {
		go func() { waited <- h.Drain(t.Context(), 100*time.Millisecond) }()
	}
	var longest time.Duration
	for range 4 {
		longest = max(longest, <-waited)
	}
	if longest < 90*time.Millisecond {
		t.Fatalf("four at once waited only %v for one with 100ms of patience", longest)
	}
}
