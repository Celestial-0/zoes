package botstore

import (
	"fmt"
	"slices"
	"strings"
)

const (
	// CodeBotPaused refuses a hand-off to a bot its owner paused.
	CodeBotPaused = "bot_paused"
	// CodeSelfHandoff refuses a bot handing work to itself.
	CodeSelfHandoff = "self_handoff"
	// CodeUnknownBot refuses a hand-off to a name no bot on this host has (proto.CodeUnknownBot).
	CodeUnknownBot = "unknown_bot"
)

// HopError is a hand-off the chain check refuses: CodeChainTooDeep (a worker hands nothing on), CodeBotPaused,
// CodeSelfHandoff or CodeUnknownBot. From and To are the bots: ids as CheckHop returns them, names once a caller swaps
// them in for the message. To is "" for a worker start.
type HopError struct{ Code, From, To string }

// Error speaks to the bot that tried the hand-off and says what to do instead.
func (e *HopError) Error() string {
	to := e.To
	if to == "" {
		to = "a worker"
	}
	switch e.Code {
	case CodeChainTooDeep:
		return fmt.Sprintf("You can't hand this to %s: a worker hands nothing on. Do the work or report back", to)
	case CodeBotPaused:
		return fmt.Sprintf("%s is paused by its owner and takes no hand-offs now; do the work yourself or ask the owner", to)
	case CodeSelfHandoff:
		return fmt.Sprintf("%s is you, and you can't hand work to yourself; do it, or leave bot out to start a worker", to)
	case CodeUnknownBot:
		return fmt.Sprintf("No bot on this host is named %s; call list_bots for their names", to)
	}
	return e.Code
}

// CheckHop rules on a session handing work to bot to (nil starts a worker). from is the caller's run, nil for a
// session that is no bot. A worker is a leaf; any other caller may hand work to any bot on the host but itself or a
// paused one. Depth is recorded, never capped: there is no loop check either.
func CheckHop(from *Run, to *Bot) *HopError {
	hop := &HopError{To: ""}
	if from != nil {
		hop.From = from.BotID
	}
	if to != nil {
		hop.To = to.ID
	}
	switch {
	case from != nil && from.Kind == KindWorker:
		hop.Code = CodeChainTooDeep
	case to == nil:
		return nil
	case from != nil && from.BotID == to.ID:
		hop.Code = CodeSelfHandoff
	case to.Paused:
		hop.Code = CodeBotPaused
	default:
		return nil
	}
	return hop
}

// FindAny is the bot on this host named name, case-insensitive (names are unique per host); ErrUnknown when none.
func (s *Store) FindAny(name string) (Bot, error) {
	all, err := s.Bots()
	if err != nil {
		return Bot{}, err
	}
	name = strings.TrimSpace(name)
	if i := slices.IndexFunc(all, func(b Bot) bool { return strings.EqualFold(b.Name, name) }); i >= 0 {
		return all[i], nil
	}
	return Bot{}, ErrUnknown
}
