package botstore

import "testing"

func TestHandingATicketAgainReplacesTheBotItWasHandedTo(t *testing.T) {
	f := newStore(t)
	if _, ok, err := f.s.TicketHandoff("tk-1"); ok || err != nil {
		t.Fatalf("an unhanded ticket = %v, %v", ok, err)
	}
	if err := f.s.HandTicket("tk-1", "bot-a", 10); err != nil {
		t.Fatal(err)
	}
	if err := f.s.HandTicket("tk-1", "bot-b", 20); err != nil {
		t.Fatal(err)
	}
	if h, ok, err := f.s.TicketHandoff("tk-1"); err != nil || !ok || h != (Handoff{BotID: "bot-b", At: 20}) {
		t.Fatalf("handoff = %+v, %v, %v", h, ok, err)
	}
}
