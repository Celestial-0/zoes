package wsserver

import (
	"cmp"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"slices"
	"strings"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// templateVerb serves template.list, template.save and template.delete to a conn that offers bots.v2; without
// the cap they are as unknown as they were before it.
func (c *conn) templateVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	switch m.Type {
	case "template.list":
		c.pushTemplates(m.ID)
	case "template.save":
		c.templateDone(m, c.s.saveTemplate(m.GroupID, m.Name))
	case "template.delete":
		c.templateDone(m, c.s.deleteTemplate(m.TemplateID))
	default:
		return c.notImplemented(m)
	}
	return nil
}

// templateDone answers m: ack, unknown_group for a save of a group that isn't there, else the error. The
// template.list push follows a change by itself (the store's feed).
func (c *conn) templateDone(m proto.ClientMessage, err error) {
	switch {
	case err == nil:
		c.send(proto.NewAck(m.ID))
	case m.Type == "template.save" && errors.Is(err, botstore.ErrUnknown):
		c.send(proto.NewErrorCode(m.ID, proto.CodeUnknownGroup, "there's no group "+m.GroupID))
	default:
		c.send(proto.NewError(m.ID, err.Error()))
	}
}

// pushTemplates sends every template a group can be made from: the answer to template.list id, or with id "" the
// push after a change.
func (c *conn) pushTemplates(id string) {
	ts, err := bots.List(c.s.Bots)
	if err != nil {
		log.Printf("templates: listing: %v", err)
		if id != "" {
			c.send(proto.NewError(id, err.Error()))
		}
		return
	}
	c.send(proto.NewTemplateList(id, templateInfos(ts)))
}

// templateInfos are ts as clients list them: members by key and name with their skills' names, the connectors
// they ask for, and how many paused automations they bring.
func templateInfos(ts []botstore.Template) []proto.TemplateInfo {
	out := make([]proto.TemplateInfo, 0, len(ts))
	for _, t := range ts {
		info := proto.TemplateInfo{ID: t.ID, Name: t.Name, Source: proto.TemplateUser, Description: t.Description,
			GitHubIdentity: t.Identity, Members: []proto.TemplateMemberInfo{}, Connectors: []string{}}
		for _, m := range t.Members {
			skills := []string{}
			for p := range m.Skills {
				if name, rest, ok := strings.Cut(p, "/"); ok && rest == "SKILL.md" {
					skills = append(skills, name)
				}
			}
			slices.Sort(skills)
			info.Members = append(info.Members, proto.TemplateMemberInfo{Key: m.Key, Name: m.Name, Model: m.Model, Skills: skills})
			for _, name := range m.Connectors {
				if !slices.Contains(info.Connectors, name) {
					info.Connectors = append(info.Connectors, name)
				}
			}
			info.Automations += len(m.Automations)
		}
		out = append(out, info)
	}
	return out
}

// saveTemplate saves group id as the owner's template called name (the group's name when blank), its bots'
// automations kept as definitions.
func (s *Server) saveTemplate(groupID, name string) error {
	t, ids, err := s.Bots.TemplateOf(groupID)
	if err != nil {
		return err
	}
	if s.Automations != nil {
		autos, _ := s.Automations.Snapshot()
		for i, id := range ids {
			t.Members[i].Automations = templateAutomations(autos, id)
		}
	}
	_, err = bots.Save(s.Bots, t, cmp.Or(strings.TrimSpace(name), t.Name), time.Now().UnixMilli())
	return err
}

// deleteTemplate deletes the owner's template id: its folder goes to the trash.
func (s *Server) deleteTemplate(id string) error {
	err := s.Bots.DeleteTemplate(id)
	if !errors.Is(err, botstore.ErrUnknown) {
		return err
	}
	return fmt.Errorf("there's no template %q", id)
}

// templateAutomations are bot's automations as a template keeps them: what runs, how and when. Never whether
// it is on or who turned it on, its session, folder or branch, its webhook secret or token, or who made it.
func templateAutomations(autos []proto.Automation, bot string) []botstore.TemplateAutomation {
	var out []botstore.TemplateAutomation
	for _, a := range autos {
		if a.BotID != bot {
			continue
		}
		schedule, err := json.Marshal(a.Schedule)
		if err != nil {
			continue
		}
		out = append(out, botstore.TemplateAutomation{Name: a.Name, Prompt: a.Prompt, Provider: a.Provider, Schedule: schedule,
			Access: a.Access, Model: a.Model, Effort: a.Effort, NewWorktree: a.NewWorktree, Webhook: a.Webhook})
	}
	return out
}

// pausedAutomation is template automation t made for bot in folder, off: nobody has turned it on, so nobody
// approves its runs yet (decision 5).
func pausedAutomation(t botstore.TemplateAutomation, bot, folder string) (proto.Automation, error) {
	var schedule proto.Schedule
	if err := json.Unmarshal(t.Schedule, &schedule); err != nil {
		return proto.Automation{}, err
	}
	return proto.Automation{Name: t.Name, Prompt: t.Prompt, Provider: t.Provider, Folder: folder, Schedule: schedule,
		Access: t.Access, Model: t.Model, Effort: t.Effort, NewWorktree: t.NewWorktree, Webhook: t.Webhook, BotID: bot}, nil
}
