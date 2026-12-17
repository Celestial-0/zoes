package automation

import (
	"cmp"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/launch"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
)

// Spec is the Session run starts: the folder as it is, or a fresh Worktree off
// the automation's base that pocketd names from the prompt, with its model and
// effort, on its access, else the agent's own permission settings. It is a
// chat for an agent whose run is followed only there. A bot's automation starts
// a new automation run of its bot, approved by whoever turned it on; AsBot then
// narrows its access to the bot's.
func Spec(a proto.Automation, run string) proto.LaunchSpec {
	checkout := proto.Checkout{Worktree: a.Folder}
	if a.NewWorktree {
		// The name holds only until pocketd names the branch from the prompt; the run's ID keeps it free.
		checkout = proto.Checkout{New: &proto.NewWorktree{Name: "automation-" + run[:min(8, len(run))], Base: a.Base, AutoName: true}}
	}
	s := proto.LaunchSpec{
		Project:  a.Folder,
		Checkout: checkout,
		Provider: a.Provider,
		Model:    a.Model,
		Effort:   a.Effort,
		Access:   cmp.Or(a.Access, "settings"),
		Prompt:   Prompt(a),
		Chat:     providers.Get(a.Provider).OnlyChats(),
	}
	if a.BotID != "" {
		// Only the owner's client runs one nobody turned on ("Run now"); a bot never can.
		s.Bot = &bots.Bot{ID: a.BotID, Kind: botstore.KindAutomation, Automation: a.ID, Approver: cmp.Or(a.EnabledBy, botstore.Owner)}
	}
	return s
}

// AsBot is s for b, the bot a runs as: on the harness b runs on now, no broader than the automation's own access nor
// the bot's. An automation with no access of its own runs at the bot's. A model and effort a saved for another harness
// give way to the bot's; on the same one, the launch puts the bot's over a's when the bot sets them.
func AsBot(s proto.LaunchSpec, a proto.Automation, b botstore.Bot) proto.LaunchSpec {
	if s.Provider != b.Harness() {
		s.Provider, s.Model, s.Effort = b.Harness(), b.Model, b.Effort
		s.Chat = providers.Get(s.Provider).OnlyChats()
	}
	s.Chat = s.Chat || launch.ChatOnlyBot(s.Provider)
	s.Access = cmp.Or(botstore.Strictest(a.Access, b.Access), s.Access)
	return s
}
