package peer

import (
	"errors"
	"fmt"
	"strings"

	"pocketd/internal/proto"
	"pocketd/internal/terminal"
)

// Needs is the allowlist of verbs, keyed "surface:verb". A verb missing here
// is refused for everyone. ops principals are only ever owner or PTY, so ops
// verbs that need spawn need owner too.
var Needs = map[string]Scope{
	"ws:host.links.list":         Own,
	"ws:host.links.set":          Own,
	"ws:host.links.configure":    Own,
	"ops:link.task":              Own,
	"ops:port.dial":              Own,
	"ops:sim.dial":               Own,
	"ws:task.bridge":             Own,
	"ws:task.result":             Own,
	"ws:machine.tasks.list":      Own,
	"ws:machine.tasks.set":       Own,
	"ws:agent.list":              Observe,
	"ws:agent.timeline":          Observe,
	"ws:agent.view":              Observe,
	"ws:agent.seen":              Observe,
	"ws:project.list":            Observe,
	"ws:agent.prompt":            Drive,
	"ws:agent.handoff.preview":   Own,
	"ws:agent.handoff":           Own,
	"ws:agent.interrupt":         Drive,
	"ws:agent.send_now":          Drive,
	"ws:agent.compact":           Drive,
	"ws:agent.close":             Drive,
	"ws:agent.settings":          Drive,
	"ws:agent.pin":               Drive,
	"ws:agent.retitle":           Drive,
	"ws:agent.rename":            Drive,
	"ws:agent.btw":               Drive,
	"ws:agent.suggest":           Drive,
	"ws:agent.remote_control":    Drive,
	"ws:agent.delegations":       Observe,
	"ws:queue.list":              Observe,
	"ws:checkpoint.list":         Observe,
	"ws:checkpoint.preview":      Observe,
	"ws:checkpoint.rewind":       Drive,
	"ws:queue.edit":              Drive,
	"ws:queue.cancel":            Drive,
	"ws:queue.reorder":           Drive,
	"ws:queue.send_now":          Drive,
	"ws:permission.resolve":      Approve,
	"ws:pair.begin":              Own,
	"ws:agent.create":            Spawn,
	"ws:agent.providers":         Observe,
	"ws:agent.commands":          Observe,
	"ws:skills.list":             Observe,
	"ws:agent.mcp":               Observe,
	"ws:agent.mcp.act":           Drive,
	"ws:config.set":              Own,
	"ws:worktree.rename":         Own,
	"ws:local.create":            Own,
	"ws:local.rename":            Own,
	"ws:local.delete":            Own,
	"ws:project.add":             Own,
	"ws:project.remove":          Own,
	"ws:project.set":             Own,
	"ws:project.setup":           Own,
	"ws:project.unbundle":        Own,
	"ws:project.setup.cancel":    Own,
	"ws:project.setup.check":     Own,
	"ws:project.ignored.list":    Own,
	"ws:worktree.track":          Own,
	"ws:settings.shared":         Own,
	"ws:automation.save":         Own,
	"ws:automation.enable":       Own,
	"ws:automation.delete":       Own,
	"ws:automation.run":          Own,
	"ws:session.move":            Own,
	"ws:session.move.list":       Own,
	"ws:session.move.now":        Own,
	"ws:session.move.cancel":     Own,
	"ws:session.move.retry":      Own,
	"ws:session.move.delete":     Own,
	"ws:machine.policy.list":     Own,
	"ws:machine.policy.set":      Own,
	"ws:host.list":               Own,
	"ws:host.add":                Own,
	"ws:host.edit":               Own,
	"ws:host.remove":             Own,
	"ws:host.retry":              Own,
	"ws:host.install":            Own,
	"ws:host.sign_in":            Own,
	"ws:host.wake":               Own,
	"ws:host.sleep":              Own,
	"ws:host.agent_login":        Own,
	"ws:host.agent_login.cancel": Own,
	"ws:boat.status":             Own,
	"ws:boat.signin":             Own,
	"ws:boat.signin.cancel":      Own,
	"ws:boat.disconnect":         Own,
	"ws:boat.create":             Own,
	"ws:cloud.status":            Own,
	"ws:cloud.login":             Own,
	"ws:cloud.logout":            Own,
	"ws:cloud.machines":          Own,
	"ws:cloud.cancel":            Own,
	"ws:cloud.token":             Own,
	"ws:cloud.token.refresh":     Observe,
	"ws:cloud.route":             Own,
	"ws:cloud.deleteAccount":     Own,
	"ws:cloud.devices":           Own,
	"ws:cloud.revoke":            Own,
	"ws:board.save":              Own,
	"ws:board.delete":            Own,
	"ws:board.start":             Own,
	"ws:board.move":              Own,
	"ws:board.pick":              Own,
	"ws:board.label":             Own,
	"ws:board.close":             Own,
	"ws:board.reopen":            Own,
	"ws:board.limit":             Own,
	"ws:board.comments":          Own,
	"ws:board.comment":           Own,
	"ws:board.comment.file":      Own,
	"ws:design.list":             Own,
	"ws:design.get":              Own,
	"ws:design.import":           Own,
	"ws:design.save":             Own,
	"ws:design.folder.create":    Own,
	"ws:design.folder.rename":    Own,
	"ws:design.folder.delete":    Own,
	"ws:design.move":             Own,
	"ws:design.bind":             Own,
	"ws:design.reviewResult":     Own,
	"ws:bot.create":              Own,
	"ws:bot.update":              Own,
	"ws:bot.delete":              Own,
	"ws:bot.open":                Own,
	"ws:bot.kickoff.retry":       Own,
	"ws:bot.file.read":           Own,
	"ws:bot.file.write":          Own,
	"ws:bot.skill.approve":       Own,
	"ws:bot.skill.reject":        Own,
	"ws:group.create":            Own,
	"ws:group.update":            Own,
	"ws:group.move":              Own,
	"ws:group.delete":            Own,
	"ws:draft.accept":            Own,
	"ws:draft.dismiss":           Own,
	"ws:bot.suggestion.dismiss":  Own,
	"ws:template.list":           Own,
	"ws:template.save":           Own,
	"ws:template.delete":         Own,
	"ws:bot.connector.set":       Own,
	"ws:bot.connector.delete":    Own,
	"ws:bot.memory":              Own,
	"ws:bot.activity":            Own,
	"ws:bot.timeline":            Own,
	"ws:bot.read":                Own,
	"ws:bot.attachment":          Own,
	"ws:bot.memory.set":          Own,
	"ws:bot.memory.undo":         Own,
	"ws:bot.memory.suggest":      Own,
	"ws:bot.thread":              Own,
	"ws:bot.ticket.hand":         Own,
	"ws:bot.react":               Own,
	"ws:bot.pin":                 Own,
	"ws:bot.library":             Own,
	"ws:bot.attachment.put":      Own,
	"ws:bot.stop":                Own,
	"ws:bot.worker.stop":         Own,
	"ws:bot.proof":               Own,
	"ws:bot.goal.close":          Own,
	"ws:bot.tasks.list":          Own,
	"ws:bot.task.detail":         Own,
	"ws:bot.task.activity":       Own,
	"ws:bot.task.comments":       Own,
	"ws:bot.task.comment":        Own,
	"ws:bots.stop":               Own,
	"ws:bot.host.open":           Own,
	"ws:bot.host.pull":           Own,
	"ws:terminal.list":           Observe,
	"ws:terminal.attach":         Observe,
	"ws:terminal.detach":         Observe,
	"ws:ports.list":              Observe,
	"ws:port.stop":               Drive,
	"ws:browser.result":          Own,
	"ws:sim.open":                Drive,
	"ws:branch.list":             Observe,
	"ws:account.list":            Observe,
	"ws:git.status":              Observe,
	"ws:git.watch":               Observe,
	"ws:git.diff":                Observe,
	"ws:git.log":                 Observe,
	"ws:git.commit":              Observe,
	"ws:git.compare":             Observe,
	"ws:gh.status":               Observe,
	"ws:gh.pr":                   Observe,
	"ws:gh.prs":                  Observe,
	"ws:fs.list":                 Observe,
	"ws:fs.read":                 Observe,
	"ws:fs.search":               Observe,
	"ws:push.register":           Observe,
	"ws:push.activity":           Observe,
	"ws:push.prefs":              Observe,
	"ws:push.unregister":         Observe,
	"ws:push.test":               Observe,
	"ws:terminal.input":          Drive,
	"ws:terminal.resize":         Drive,
	"ws:terminal.create":         Drive,
	"ws:terminal.close":          Drive,
	"ws:agent.account":           Drive,
	"ws:git.stage":               Drive,
	"ws:git.discard":             Drive,
	"ws:git.commit.create":       Drive,
	"ws:git.push":                Drive,
	"ws:git.pull":                Drive,
	"ws:gh.pr.create":            Drive,
	"ws:gh.pr.merge":             Drive,
	"ws:gh.pr.ready":             Drive,
	"ws:gh.thread.reply":         Drive,
	"ws:gh.thread.resolve":       Drive,
	"ws:attach.put":              Drive,
	"ws:worktree.create":         Spawn,
	"ws:worktree.delete":         Spawn,
	"ws:worktree.inspect":        Spawn,
	"ops:launch-exit":            Observe,
	"ops:config-set":             Own,
	// github-token is the owner's here. A Bot's own terminal gets one too, through BotToken, which the
	// ops server calls for a PTY peer instead of this map.
	"ops:github-token":            Own,
	"ops:upgrade":                 Own,
	"ops:list":                    Observe,
	"ops:status":                  Observe,
	"ops:hook":                    Observe,
	"ops:pipe":                    Observe,
	"ops:spawn":                   Own,
	"ops:attach":                  Own,
	"ops:screen":                  Own,
	"ops:resize":                  Own,
	"ops:close":                   Own,
	"ops:input":                   Own,
	"ops:prompt":                  Own,
	"ops:cloud.status":            Own,
	"ops:cloud.login":             Own,
	"ops:cloud.logout":            Own,
	"ops:cloud.cancel":            Own,
	"ops:devices":                 Own,
	"ops:devices.rename":          Own,
	"ops:devices.revoke":          Own,
	"ops:pair.begin":              Own,
	"ops:session.move.checkpoint": Own,
	"ops:session.move.metadata":   Own,
	"ops:session.move.busy":       Own,
	"ops:session.move.stop":       Own,
	"ops:session.move.close":      Own,
	"ops:session.move.guard":      Own,
	"ops:exec":                    Own,
	"ops:stats":                   Own,
	"ops:fs.list":                 Own,
	"ops:git.origin":              Own,
	"ops:fs.fingerprint":          Own,
	"ops:fs.stat":                 Own,
	"ops:fs.read":                 Own,
	"ops:fs.write":                Own,
	"ops:fs.append":               Own,
	"ops:fs.mkdir":                Own,
	"ops:fs.rename":               Own,
	"ops:fs.remove":               Own,
	"ops:fs.trash":                Own,
	"ops:fs.realpath":             Own,
	"ops:fs.find":                 Own,
	"ops:env.get":                 Own,
	"ops:worktree.subagents":      Own,
	"ops:owner.revokeSelf":        Own,
	"ops:accounts":                Own,
	"ops:accounts.usage":          Own,
	"ops:accounts.signin":         Own,
	"ops:accounts.rename":         Own,
	"ops:accounts.default":        Own,
	"ops:accounts.signout":        Own,
	"ops:accounts.remove":         Own,
	"ops:accounts.switch":         Own,
	"ops:accounts.autoswitch":     Own,
	"ops:voice.check":             Own,
	"ops:voice.start":             Own,
	"ops:voice.heard":             Own,
	"ops:voice.stop":              Own,
	"ops:voice.cancel":            Own,
}

var guarded = map[string]bool{
	"ws:agent.prompt": true, "ws:agent.interrupt": true, "ws:agent.send_now": true, "ws:agent.compact": true, "ws:agent.close": true, "ws:agent.settings": true,
	"ops:input": true, "ops:prompt": true,
}

type Refusal struct{ Code, Message string }

// CodeOf is the wire error code for err, or "" when it has none.
func CodeOf(err error) string {
	if r, ok := errors.AsType[*Refusal](err); ok {
		return r.Code
	}
	if errors.Is(err, terminal.ErrPromptTooLarge) {
		return proto.CodePromptTooLarge
	}
	return ""
}

func (r *Refusal) Error() string { return r.Message }

// Check refuses verb unless p may run it. asking names the target Terminal
// when it waits on an ask, else "". For a PTY peer the ask guard comes before
// scope, so a refused self-approval reads as ask_open, not a missing scope.
func (p Principal) Check(verb, asking, text string) *Refusal {
	_, bare, _ := strings.Cut(verb, ":")
	if p.Kind == MCP {
		return &Refusal{proto.CodeScopeDenied, "An MCP token calls only the MCP tools, not " + bare}
	}
	if p.Kind == PTY && asking != "" && guarded[verb] {
		return &Refusal{proto.CodeAskOpen, fmt.Sprintf("Terminal %s is waiting on an ask; answer it from the desktop or phone", asking)}
	}
	if p.Kind == PTY && (verb == "ws:agent.prompt" || verb == "ops:prompt") && (strings.HasPrefix(text, "!") || strings.HasPrefix(text, "/")) {
		return &Refusal{proto.CodePromptRefused, "agent prompts can't start with ! or /"}
	}
	need, ok := Needs[verb]
	if !ok {
		return &Refusal{proto.CodeScopeDenied, bare + " is not a known verb"}
	}
	if !p.Has(need) {
		return &Refusal{proto.CodeScopeDenied, fmt.Sprintf("%s needs %s; run it outside Pocket Terminals, or against a scratch pocketd (POCKETD_SOCK)", bare, need)}
	}
	return nil
}

// BotSession is the session a PTY peer's Terminal runs, as far as a github-token request needs it.
type BotSession struct {
	// Bot is whether the session runs as a bot.
	Bot bool
	// Repo is "owner/name" of the github.com repository the session's checkout came from; "" when
	// pocketd can't tell, which refuses the request.
	Repo string
}

// BotToken refuses who the bots' GitHub App token for repo unless who is a bot's own
// terminal asking for its own checkout's repository. It is the only way a PTY peer gets a token: an
// ordinary session's terminal, a user's own shell inside Pocket, and a Bot naming another repository are
// all refused, as every PTY peer was before. It fails closed, so a peer of any other kind is refused and
// goes on to the owner scope Needs asks for.
func BotToken(who Principal, repo string, sess BotSession) *Refusal {
	switch {
	case who.Kind != PTY:
		return &Refusal{proto.CodeScopeDenied, "github-token is the owner's, or a bot's own session's"}
	case who.Terminal == "":
		return &Refusal{proto.CodeScopeDenied, "github-token needs owner; this process runs in no Pocket session"}
	case !sess.Bot:
		return &Refusal{proto.CodeScopeDenied, "session " + who.Terminal + " is no bot, so it has no GitHub App credentials"}
	case sess.Repo == "":
		return &Refusal{proto.CodeScopeDenied, "pocketd can't tell which github.com repository session " + who.Terminal + " is checked out on"}
	case !strings.EqualFold(repo, sess.Repo):
		return &Refusal{proto.CodeScopeDenied, "bot session " + who.Terminal + " gets a token for " + sess.Repo + ", not for " + repo}
	}
	return nil
}
