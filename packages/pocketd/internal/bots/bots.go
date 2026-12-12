// Package bots is the Claude Code plugin bots run from, the rules and preamble they are told, and the guard every
// one of them runs under.
package bots

// Plugin is the name of the Claude Code plugin the bots' shared skills and guard hook ship in.
const Plugin = "zoes"

// Bot is who a session runs as. pocketd fills it at launch from the bot record and the run record
// (internal/botstore); a client can never send one. Role and Name are what summary.bot shows: the bot's member key
// in the template it was made from, and its name.
type Bot struct {
	Role string `json:"role,omitempty"` // template member key: summary.bot.role
	ID   string `json:"id,omitempty"`   // bot id
	Name string `json:"name,omitempty"` // bot name: summary.bot.name
	Run  string `json:"run,omitempty"`  // run record id; empty on a new launch, launch fills it
	// A new run's inputs (botstore.RunSpec), read only when Run is "".
	Kind       string   `json:"kind,omitempty"`
	Parent     string   `json:"parent,omitempty"` // parent run id
	Group      string   `json:"group,omitempty"`
	Automation string   `json:"automation,omitempty"`
	Approver   string   `json:"approver,omitempty"`
	Tools      []string `json:"tools,omitempty"`
}
