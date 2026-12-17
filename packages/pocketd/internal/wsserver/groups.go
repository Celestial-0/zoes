package wsserver

import (
	"cmp"
	"errors"
	"log"
	"path/filepath"
	"slices"
	"strings"
	"time"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/launch"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
)

// groupVerb serves group.create, group.update, group.move and group.delete to a conn that offers bots.v2; without
// the cap they are as unknown as they were before it. Each answers ack or a coded error.
func (c *conn) groupVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	var touched []string
	var err error
	switch m.Type {
	case "group.create":
		touched, err = c.s.createGroup(m)
	case "group.update":
		touched, err = c.s.updateGroup(m)
	case "group.move":
		touched, err = c.s.Bots.MoveBot(m.BotID, m.GroupID)
	default:
		touched, err = c.s.deleteGroup(m.GroupID)
	}
	c.groupDone(m, touched, err)
	return nil
}

// groupDone answers m. touched are the bots whose roster the change altered.
func (c *conn) groupDone(m proto.ClientMessage, touched []string, err error) {
	var failed *launch.Failure
	switch {
	case err == nil:
		c.s.regrouped(touched) // before the ack, so a message sent right after it carries the note
		c.send(proto.NewAck(m.ID))
		return
	case errors.Is(err, errOwnLoginNotAcknowledged):
		c.send(proto.NewErrorCode(m.ID, proto.CodeOwnLoginNotAcknowledged, err.Error()))
	case errors.As(err, &failed):
		c.send(proto.NewCodedError(m.ID, failed.Code, failed.Message, failed.Detail))
	case errors.Is(err, errUnknownProject):
		c.send(proto.NewErrorCode(m.ID, proto.CodeUnknownProject, err.Error()))
	case errors.Is(err, botstore.ErrUnknownMember):
		c.send(proto.NewErrorCode(m.ID, proto.CodeUnknownBot, err.Error()))
	case errors.Is(err, botstore.ErrUnknown):
		c.send(proto.NewErrorCode(m.ID, proto.CodeUnknownGroup, err.Error()))
	default:
		c.send(proto.NewError(m.ID, err.Error()))
	}
	// The client shows its change before asking; the lists as they stand take a refused one back.
	if c.stopBots != nil {
		c.pushBots()
	}
}

// regrouped tells the live sessions of botIDs, whose roster a group change altered, on their next turn.
func (s *Server) regrouped(botIDs []string) {
	if s.Launch != nil {
		s.Launch.Bots.Regrouped(botIDs)
	}
}

// groupProject is the id of the listed project at path; "" for no path; errUnknownProject for one not listed.
func (s *Server) groupProject(path string) (string, error) {
	if path == "" {
		return "", nil
	}
	var f registry.File
	if s.Registry != nil {
		f = s.Registry.Load()
	}
	for _, p := range f.Projects {
		if filepath.Clean(p) == filepath.Clean(path) && f.Repos[p].ID != "" {
			return f.Repos[p].ID, nil
		}
	}
	return "", errUnknownProject
}

// createGroup makes the group m asks for: from a template, or of m.Members. It returns the bots now in it.
func (s *Server) createGroup(m proto.ClientMessage) ([]string, error) {
	if err := ownLogin("", m.GitHubIdentity, m.AckOwnLogin); err != nil {
		return nil, err
	}
	project, err := s.groupProject(m.Project)
	if err != nil {
		return nil, err
	}
	if m.Template != "" {
		return s.templateGroup(m, project)
	}
	if err := s.Bots.CheckRoster(m.Members); err != nil {
		return nil, err
	}
	left, err := s.Bots.GroupMates(m.Members)
	if err != nil {
		return nil, err
	}
	_, err = s.Bots.CreateGroup(botstore.Group{Name: m.Name, Project: project, GitHubIdentity: m.GitHubIdentity},
		m.Members, time.Now().UnixMilli())
	if err != nil {
		return nil, err
	}
	touched := append(left, m.Members...)
	slices.Sort(touched)
	return slices.Compact(touched), nil
}

// templateGroup makes a group from template m.Template (one pocketd ships or one the owner saved) in project, less
// the members m.Omit names, called m.Name and with m.GitHubIdentity when given, and returns its bots. Each member's
// automations are made paused in the group's project; a group with no project gets none (an automation runs in a
// project folder).
func (s *Server) templateGroup(m proto.ClientMessage, project string) ([]string, error) {
	t, err := bots.Find(s.Bots, m.Template)
	if err != nil {
		return nil, err
	}
	if t, err = t.Without(m.Omit); err != nil {
		return nil, err
	}
	t.Name = cmp.Or(strings.TrimSpace(m.Name), t.Name)
	t.Identity = cmp.Or(m.GitHubIdentity, t.Identity)
	now := time.Now()
	_, made, err := s.Bots.CreateFromTemplate(t, "", project, now.UnixMilli())
	if err != nil {
		return nil, err
	}
	ids := make([]string, 0, len(made))
	for i, b := range made {
		ids = append(ids, b.ID)
		if s.Automations == nil || m.Project == "" {
			continue
		}
		for _, ta := range t.Members[i].Automations {
			a, err := pausedAutomation(ta, b.ID, m.Project)
			if err == nil {
				_, err = s.Automations.Save(a, now)
			}
			if err != nil {
				log.Printf("templates: %s's automation %q: %v", b.Name, ta.Name, err)
			}
		}
	}
	return ids, nil
}

// updateGroup applies m's patch and returns the bots whose roster changed. A patch moving the group onto own login
// needs m.AckOwnLogin.
func (s *Server) updateGroup(m proto.ClientMessage) ([]string, error) {
	if m.GroupPatch == nil {
		return nil, errors.New("group.update needs a patch")
	}
	if p := m.GroupPatch.GitHubIdentity; p != nil {
		g, err := s.Bots.Group(m.GroupID)
		if err != nil {
			return nil, err
		}
		if err := ownLogin(g.GitHubIdentity, *p, m.AckOwnLogin); err != nil {
			return nil, err
		}
	}
	_, touched, err := s.Bots.UpdateGroup(m.GroupID, botstore.GroupPatch{
		Name: m.GroupPatch.Name, Members: m.GroupPatch.Members, GitHubIdentity: m.GroupPatch.GitHubIdentity,
	})
	return touched, err
}

// deleteGroup deletes group id (its folder to the trash) and returns the bots that were in it.
func (s *Server) deleteGroup(id string) ([]string, error) {
	ms, err := s.Bots.Members(id)
	if err != nil {
		return nil, err
	}
	if err := s.Bots.DeleteGroup(id); err != nil {
		return nil, err
	}
	ids := make([]string, 0, len(ms))
	for _, b := range ms {
		ids = append(ids, b.ID)
	}
	return ids, nil
}
