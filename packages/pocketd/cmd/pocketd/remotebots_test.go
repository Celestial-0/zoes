package main

import (
	"errors"
	"strings"
	"testing"

	"pocketd/internal/botstore"
	"pocketd/internal/wsserver"
)

func TestAShipmentTooBigForOneMessageIsRefusedBeforeItIsSentAndSaysSo(t *testing.T) {
	small := map[string]any{"type": "bot.host.open", "shipment": botstore.Shipment{Files: map[string][]byte{"SOUL.md": []byte("hi")}}}
	if err := fitsAFrame(small); err != nil {
		t.Fatalf("a small shipment: %v", err)
	}
	big := map[string]any{"type": "bot.host.open", "shipment": botstore.Shipment{Files: map[string][]byte{"notes.md": make([]byte, wsserver.MaxFrame)}}}
	err := fitsAFrame(big)
	if !errors.Is(err, errShipmentTooBig) {
		t.Fatalf("a shipment over a frame: err = %v", err)
	}
	var r remoteBots
	if why := r.why("host", err); !strings.HasPrefix(why, "The bot's folder is too big") {
		t.Fatalf("why = %q", why)
	}
}
