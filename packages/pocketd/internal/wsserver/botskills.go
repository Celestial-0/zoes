package wsserver

import (
	"errors"
	"log"
	"slices"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

// botSkillVerb approves or rejects one of a bot's skills for the owner. The change reaches every owner
// connection through the bots feed; a refused approval sends the bot's skills as they stand, so the client
// shows what changed.
func (c *conn) botSkillVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	var err error
	if m.Type == "bot.skill.approve" {
		err = c.s.Bots.ApproveSkill(m.BotID, m.Name, m.Sha, time.Now().UnixMilli())
	} else {
		err = c.s.Bots.RejectSkill(m.BotID, m.Name)
	}
	switch {
	case err == nil:
		c.send(proto.NewAck(m.ID))
	case errors.Is(err, botstore.ErrUnknown):
		c.send(proto.NewErrorCode(m.ID, proto.CodeUnknownBot, "This bot or skill is gone"))
	case errors.Is(err, botstore.ErrSkillChanged):
		c.send(proto.NewErrorCode(m.ID, proto.CodeStaleFile, err.Error()))
		c.pushSkills(m.BotID)
	default:
		c.send(proto.NewError(m.ID, err.Error()))
	}
	return nil
}

// pushSkills sends bot's skills as they stand on disk, each with whether the owner approved that file.
func (c *conn) pushSkills(bot string) {
	skills, err := c.s.Bots.Skills(bot)
	if err != nil {
		log.Printf("bots: listing the skills of %s: %v", bot, err)
		return
	}
	infos := make([]proto.SkillInfo, 0, len(skills))
	for _, s := range skills {
		infos = append(infos, proto.SkillInfo{Name: s.Name, Sha: s.Sha, Approved: s.Approved})
	}
	c.send(proto.NewBotSkills(bot, infos))
}
