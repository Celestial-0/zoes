package proto

import (
	"bytes"
	"encoding/json"
	"io/fs"
	"maps"
	"slices"
	"strings"

	"pocketd/internal/botstore"
	"pocketd/internal/providers"
)

// The bots.v2 client verbs (generic bots, Phase 1). Every one is the owner's (peer.Needs) and gated on CapBotsV2.
var botVerbs = map[string]verbDecoder{
	"bot.create": func(f fields, m *ClientMessage) bool {
		return named(f, m) && f.optionalString("hostId", &m.HostID) && f.optionalString("project", &m.Project) &&
			f.optionalString("template", &m.Template) && f.optionalString("job", &m.Job) && f.optionalString("avatar", &m.Avatar) &&
			f.optionalString("githubIdentity", &m.GitHubIdentity) && (m.GitHubIdentity == "" || slices.Contains(GitHubIdentities, m.GitHubIdentity)) &&
			f.optionalBool("ackOwnLogin", &m.AckOwnLogin) && f.optionalString("automationId", &m.AutomationID) &&
			f.optionalString("agent", &m.BotAgent) && f.optionalList("workers", &m.Workers) &&
			f.optionalList("projects", &m.Projects) && distinct(m.Projects)
	},
	"bot.update": func(f fields, m *ClientMessage) bool {
		m.BotPatch = new(BotPatch)
		return botRef(f, m) && strict(f["patch"], m.BotPatch) && m.BotPatch.valid() && f.optionalBool("ackOwnLogin", &m.AckOwnLogin)
	},
	"bot.delete": botRef,
	"bot.open":   botRef,
	"bot.thread": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.text("agentId", &m.AgentID) && f.text("taskId", &m.TaskID) && ValidLocalID(m.TaskID) && f.text("title", &m.Title) && f.text("text", &m.Text) && f.optionalString("project", &m.Project)
	},
	"bot.kickoff.retry": botRef,
	"bot.file.read":     func(f fields, m *ClientMessage) bool { return botRef(f, m) && botPath(f, m) },
	"bot.file.write": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && botPath(f, m) && f.get("content", &m.Content) && len(m.Content) <= MaxBotFileBytes && f.get("baseRevision", &m.BaseRevision)
	},
	"bot.skill.approve": func(f fields, m *ClientMessage) bool { return botRef(f, m) && skillRef(f, m) && f.text("sha", &m.Sha) },
	"bot.skill.reject":  func(f fields, m *ClientMessage) bool { return botRef(f, m) && skillRef(f, m) },
	"bot.connector.set": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && connectorRef(f, m) && object(f["config"], &m.Config) &&
			(!f.has("secrets") || f.get("secrets", &m.Secrets) && !slices.Contains(slices.Collect(maps.Values(m.Secrets)), ""))
	},
	"bot.connector.delete": func(f fields, m *ClientMessage) bool { return botRef(f, m) && connectorRef(f, m) },
	"bot.memory":           botRef,
	"bot.activity":         botRef,
	"bot.suggestion.dismiss": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.text("suggestionId", &m.SuggestionID)
	},
	"bot.stop":        botRef,
	"bot.worker.stop": workerRef,
	"bot.proof":       workerRef,
	"bot.goal.close":  func(f fields, m *ClientMessage) bool { return botRef(f, m) && f.text("goalId", &m.GoalID) },
	"bots.stop":       func(fields, *ClientMessage) bool { return true },
	"bot.react": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && itemRef(f, m) && f.get("emoji", &m.Emoji) && slices.Contains(botstore.Reactions, m.Emoji)
	},
	"bot.pin": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && itemRef(f, m) && f.get("pinned", &m.Pinned)
	},
	"bot.library": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.get("filter", &m.Filter) && slices.Contains(LibraryFilters, m.Filter) &&
			f.get("order", &m.Order) && (m.Order == "newest" || m.Order == "oldest") &&
			f.optionalString("query", &m.Query) && (!f.has("before") || f.get("before", &m.After) && m.After > 0)
	},
	"bot.attachment.put": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.get("fileId", &m.FileID) && ValidLocalID(m.FileID) && f.text("name", &m.Name) &&
			f.integer("index", &m.Index, 0, maxCount) && f.bytes("data", &m.Data, AttachChunk) && f.get("last", &m.Last)
	},
	"bot.attachment": func(f fields, m *ClientMessage) bool { return botRef(f, m) && f.text("fileId", &m.FileID) },
	"bot.read": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.text("agentId", &m.AgentID) && f.integer("seq", &m.Seq, 1, 1<<53) && f.optionalBool("unread", &m.Unread)
	},
	"bot.timeline": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.optionalString("agentId", &m.AgentID) && f.optional("beforeSeq", &m.BeforeSeq) &&
			f.optional("limit", &m.Limit) && (m.Limit == nil || *m.Limit >= 1 && *m.Limit <= 500) && (m.AgentID == "") == (m.BeforeSeq == nil)
	},
	"bot.memory.set": func(f fields, m *ClientMessage) bool {
		if f["notes"] != nil || f["previousNotes"] != nil {
			return botRef(f, m) && f["factId"] == nil && f["state"] == nil && f["text"] == nil && f["forget"] == nil && f["project"] == nil &&
				f.get("previousNotes", &m.PreviousNotes) && m.PreviousNotes != nil && f.get("notes", &m.Notes) && m.Notes != nil
		}
		if f.has("project") {
			m.FactProject = new(string)
			if !f.get("project", m.FactProject) {
				return false
			}
		}
		return botRef(f, m) && f.text("factId", &m.FactID) && f.optionalString("state", &m.FactState) &&
			f.optionalString("text", &m.Text) && f.optionalBool("forget", &m.Forget) &&
			(m.FactState == "" || slices.Contains(FactStates, m.FactState)) && oneOf(m.FactState != "", m.Text != "", m.Forget, m.FactProject != nil)
	},
	"bot.memory.suggest": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.text("text", &m.Text) && f.text("quote", &m.Quote) && f.optionalString("project", &m.Project)
	},
	"bot.memory.undo": func(f fields, m *ClientMessage) bool { return botRef(f, m) && f.text("entryId", &m.EntryID) },
	"bot.ticket.hand": func(f fields, m *ClientMessage) bool { return botRef(f, m) && f.text("ticketId", &m.TicketID) },
	"group.create": func(f fields, m *ClientMessage) bool {
		return named(f, m) && f.optionalString("template", &m.Template) && f.optionalList("omit", &m.Omit) &&
			f.optionalString("project", &m.Project) && f.optionalList("members", &m.Members) && distinct(m.Members) &&
			(len(m.Members) > 0 || m.Template != "") &&
			f.get("githubIdentity", &m.GitHubIdentity) && slices.Contains(GitHubIdentities, m.GitHubIdentity) &&
			f.optionalBool("ackOwnLogin", &m.AckOwnLogin)
	},
	"group.update": func(f fields, m *ClientMessage) bool {
		m.GroupPatch = new(GroupPatch)
		return groupRef(f, m) && strict(f["patch"], m.GroupPatch) && m.GroupPatch.valid() && f.optionalBool("ackOwnLogin", &m.AckOwnLogin)
	},
	"group.delete": groupRef,
	"group.move":   func(f fields, m *ClientMessage) bool { return botRef(f, m) && f.optionalString("groupId", &m.GroupID) },
	"draft.accept": func(f fields, m *ClientMessage) bool {
		if !draftRef(f, m) {
			return false
		}
		if !f.has("edits") {
			return true
		}
		m.Edits = new(DraftBody)
		return strict(f["edits"], m.Edits) && m.Edits.Valid()
	},
	"draft.dismiss":   draftRef,
	"template.list":   func(fields, *ClientMessage) bool { return true },
	"template.save":   func(f fields, m *ClientMessage) bool { return groupRef(f, m) && named(f, m) },
	"template.delete": func(f fields, m *ClientMessage) bool { return f.text("templateId", &m.TemplateID) },
}

// BotVerbs are the bots.v2 client verbs, sorted.
func BotVerbs() []string {
	return slices.Sorted(maps.Keys(botVerbs))
}

func botVerb(f fields, m *ClientMessage) (handled, ok bool) {
	decode, handled := botVerbs[m.Type]
	return handled, handled && decode(f, m)
}

func named(f fields, m *ClientMessage) bool {
	return f.text("name", &m.Name) && strings.TrimSpace(m.Name) != ""
}

func itemRef(f fields, m *ClientMessage) bool {
	return f.text("agentId", &m.AgentID) && f.text("itemId", &m.ItemID)
}

// promptNote reads what agent.prompt to a bot's Home chat may carry besides its text.
func (f fields) promptNote(m *ClientMessage) bool {
	if f.has("replyTo") {
		m.ReplyTo = new(ReplyTo)
		if !f.get("replyTo", m.ReplyTo) || m.ReplyTo.AgentID == "" || m.ReplyTo.ItemID == "" {
			return false
		}
	}
	return f.optionalList("files", &m.FileIDs) && distinct(m.FileIDs)
}

func botRef(f fields, m *ClientMessage) bool { return f.text("botId", &m.BotID) }
func workerRef(f fields, m *ClientMessage) bool {
	return botRef(f, m) && f.text("taskId", &m.TaskID)
}

func groupRef(f fields, m *ClientMessage) bool { return f.text("groupId", &m.GroupID) }
func draftRef(f fields, m *ClientMessage) bool { return f.text("draftId", &m.DraftID) }

// botPath is a path inside the bot's folder: relative, slash-separated, no "." or ".." element. Which files a client
// may touch is botstore's rule, not the decoder's.
func botPath(f fields, m *ClientMessage) bool {
	return f.text("path", &m.Path) && fs.ValidPath(m.Path) && m.Path != "."
}

func skillRef(f fields, m *ClientMessage) bool {
	return f.text("name", &m.Name) && ValidSkillName(m.Name)
}

// connectorRef names a connector; which names botstore takes is its rule (CheckConnector).
func connectorRef(f fields, m *ClientMessage) bool { return f.text("name", &m.Name) }

// object keeps raw in dst when it is a JSON object.
func object(raw json.RawMessage, dst *json.RawMessage) bool {
	var o map[string]json.RawMessage
	if len(raw) == 0 || json.Unmarshal(raw, &o) != nil || o == nil {
		return false
	}
	*dst = raw
	return true
}

// strict decodes raw into dst refusing unknown fields, so a misspelt patch field is malformed, not ignored.
func strict(raw json.RawMessage, dst any) bool {
	if len(raw) == 0 {
		return false
	}
	d := json.NewDecoder(bytes.NewReader(raw))
	d.DisallowUnknownFields()
	return d.Decode(dst) == nil && !d.More()
}

// distinct is a list of non-empty ids, none twice.
func distinct(ids []string) bool {
	seen := map[string]bool{}
	for _, id := range ids {
		if id == "" || seen[id] {
			return false
		}
		seen[id] = true
	}
	return true
}

// oneOf is exactly one of set being true.
func oneOf(set ...bool) bool {
	n := 0
	for _, s := range set {
		if s {
			n++
		}
	}
	return n == 1
}

func filled(l *[]string) bool { return l == nil || !slices.Contains(*l, "") }

func (p BotPatch) valid() bool {
	changes := p.Name != nil || p.Project != nil || p.Model != nil || p.Effort != nil || p.Access != nil || p.GitHubIdentity != nil ||
		p.Avatar != nil || p.Paused != nil || p.Askers != nil || p.Tools != nil || p.AllTools || p.DisallowedTools != nil ||
		p.CodeWork != nil || p.OpenAtOnce != nil || p.TicketQuiet != nil || p.TicketOnlyFound != nil || p.Tickets != nil || p.BotWakes != nil ||
		p.Agent != nil || p.Workers != nil || p.Host != nil || p.Projects != nil || p.Pinned != nil || p.Job != nil ||
		p.NewWork != nil || p.Folders != nil || p.Allow != nil || p.Reviews != nil
	return changes &&
		(p.Projects == nil || distinct(*p.Projects)) &&
		(p.NewWork == nil || slices.Contains(NewWorks, *p.NewWork)) &&
		filled(p.Folders) && (p.Allow == nil || distinct(*p.Allow)) &&
		(p.Agent == nil || providers.Get(*p.Agent) != nil) &&
		(p.Workers == nil || distinct(*p.Workers) && !slices.ContainsFunc(*p.Workers, func(h string) bool { return providers.Get(h) == nil })) &&
		(p.CodeWork == nil || slices.Contains(CodeWorks, *p.CodeWork)) &&
		(p.OpenAtOnce == nil || *p.OpenAtOnce >= 1 && *p.OpenAtOnce <= MaxOpenAtOnce) &&
		(p.TicketQuiet == nil || !slices.ContainsFunc(*p.TicketQuiet, func(w string) bool { return !slices.Contains(TicketWakeKinds, w) })) &&
		(p.Name == nil || strings.TrimSpace(*p.Name) != "") &&
		(p.Host == nil || !strings.ContainsAny(*p.Host, "/ ")) &&
		(p.Access == nil || slices.Contains(PhoneAccesses, *p.Access)) &&
		(p.GitHubIdentity == nil || *p.GitHubIdentity == "" || slices.Contains(GitHubIdentities, *p.GitHubIdentity)) &&
		!(p.AllTools && p.Tools != nil) &&
		filled(p.Askers) && filled(p.Tools) && filled(p.DisallowedTools)
}

func (p GroupPatch) valid() bool {
	changes := p.Name != nil || p.Members != nil || p.GitHubIdentity != nil
	return changes &&
		(p.Name == nil || strings.TrimSpace(*p.Name) != "") &&
		(p.Members == nil || distinct(*p.Members)) &&
		(p.GitHubIdentity == nil || slices.Contains(GitHubIdentities, *p.GitHubIdentity))
}
