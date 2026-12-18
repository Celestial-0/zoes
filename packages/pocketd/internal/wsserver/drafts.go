package wsserver

import (
	"encoding/json"
	"errors"
	"log"
	"slices"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// errCredential refuses a lesson that holds what looks like a secret.
var errCredential = errors.New("A lesson can't hold a password, token or key")

// draftVerb serves draft.accept and draft.dismiss to a client speaking bots.v2; without the cap they are as
// unknown as before it.
func (c *conn) draftVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	now := time.Now().UnixMilli()
	if m.Type == "draft.dismiss" {
		c.draftDone(m.ID, c.s.Bots.DismissDraft(m.DraftID, now))
		return nil
	}
	if m.Edits != nil && m.Edits.Memory != nil && timeline.HasCredential(m.Edits.Memory.Text) {
		c.botDone(m.ID, errCredential)
		return nil
	}
	var edits json.RawMessage
	if m.Edits != nil {
		var err error
		if edits, err = json.Marshal(m.Edits); err != nil {
			c.draftDone(m.ID, err)
			return nil
		}
	}
	_, err := c.s.Bots.AcceptDraft(m.DraftID, edits, now)
	c.draftDone(m.ID, err)
	return nil
}

// draftDone answers a draft verb through botDone, plus draft_gone. A refused one changed nothing, so the drafts as
// they stand go out again and take back a change the client showed before asking.
func (c *conn) draftDone(id string, err error) {
	if errors.Is(err, botstore.ErrDraftGone) {
		c.send(proto.NewErrorCode(id, proto.CodeDraftGone, err.Error()))
	} else {
		c.botDone(id, err)
	}
	if err != nil {
		c.pushDrafts()
	}
}

// pushDrafts sends the drafts of the last 28 days whole; a read that fails sends none, and the next change tries again.
func (c *conn) pushDrafts() {
	ds, err := c.s.Bots.Drafts(time.Now().UnixMilli())
	if err != nil {
		log.Printf("bots: listing drafts: %v", err)
		return
	}
	c.send(proto.NewDraftList(draftInfos(ds)))
}

// draftInfos is ds as clients see them: the body in the DraftBody field its kind names, and the result once accepted.
// A draft whose body can't be read is logged and left out.
func draftInfos(ds []botstore.Draft) []proto.DraftInfo {
	out := make([]proto.DraftInfo, 0, len(ds))
	for _, d := range ds {
		info := proto.DraftInfo{ID: d.ID, Kind: d.Kind, ProposerBotID: d.Proposer, Status: d.Status, Why: d.Why,
			CreatedAt: d.CreatedAt, ExpiresAt: d.ExpiresAt}
		var err error
		switch d.Kind {
		case botstore.DraftBot:
			info.Bot = new(proto.BotDraft)
			err = json.Unmarshal(d.Body, info.Bot)
		case botstore.DraftSkill:
			info.Skill = new(proto.SkillDraft)
			err = json.Unmarshal(d.Body, info.Skill)
		case botstore.DraftMemory:
			info.Memory = new(proto.MemoryDraft)
			err = json.Unmarshal(d.Body, info.Memory)
		}
		if err != nil {
			log.Printf("bots: draft %s has a body clients can't read: %v", d.ID, err)
			continue
		}
		if d.Status == botstore.DraftAccepted {
			info.Result = &proto.DraftResult{BotIDs: d.Result.BotIDs}
		}
		out = append(out, info)
	}
	return out
}
