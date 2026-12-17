package orch

import (
	"encoding/json"
	"strings"

	"pocketd/internal/proto"
)

// refNote is the ref a message to a bot carries its Note in, so it stays with the message while that is queued, held or
// moved to the bot's next Home chat.
const refNote = "note:"

// Note is what the owner's message to a bot holds besides its text: what it replies to, and its files.
type Note struct {
	ReplyTo *proto.ReplyTo   `json:"replyTo,omitempty"`
	Files   []proto.ItemFile `json:"files,omitempty"`
}

// Refs is n as a message's refs; none when it holds nothing.
func (n Note) Refs() []string {
	if n.ReplyTo == nil && len(n.Files) == 0 {
		return nil
	}
	raw, _ := json.Marshal(n)
	return []string{refNote + string(raw)}
}

func NoteOf(refs []string) (n Note, ok bool) {
	for _, r := range refs {
		if raw, is := strings.CutPrefix(r, refNote); is {
			return n, json.Unmarshal([]byte(raw), &n) == nil
		}
	}
	return n, false
}

// unquoted is cmd's payload without its note's snippet, which is another one when the message is sent again while what it
// replies to still streams.
func unquoted(cmd Command) []byte {
	if cmd.Kind != CmdMessageSend {
		return cmd.Payload
	}
	var p SendPayload
	json.Unmarshal(cmd.Payload, &p)
	n, ok := NoteOf(p.Refs)
	if !ok || n.ReplyTo == nil {
		return cmd.Payload
	}
	n.ReplyTo.Snippet = ""
	p.Refs = n.Refs()
	raw, _ := json.Marshal(p)
	return raw
}
