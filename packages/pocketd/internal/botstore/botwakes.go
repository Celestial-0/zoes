package botstore

import (
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"
)

// BotWake is a rule of the bot that takes hand-offs: the bot From hands it work About, and wants an answer within
// AnswerWithinHours. A disabled rule is kept but told to no one.
type BotWake struct {
	From              string `json:"from"`
	About             string `json:"about"`
	AnswerWithinHours int    `json:"answerWithinHours"`
	Enabled           bool   `json:"enabled"`
}

// The most a bot's rules say: how many, how long About is, and the longest wait for an answer, a week.
const (
	MaxBotWakes         = 20
	MaxBotWakeAbout     = 200
	MaxAnswerWithinHour = 168
)

func readBotWakes(s string) ([]BotWake, error) {
	var l []BotWake
	if err := json.Unmarshal([]byte(s), &l); err != nil || len(l) == 0 {
		return nil, err
	}
	return l, nil
}

func jsonBotWakes(l []BotWake) string {
	if l == nil {
		l = []BotWake{}
	}
	b, _ := json.Marshal(l)
	return string(b)
}

// checkBotWakes refuses rules a bot can't keep: too many, a sender twice or the bot itself, no sender, or an About or
// a wait out of range.
func checkBotWakes(b Bot) error {
	if len(b.BotWakes) > MaxBotWakes {
		return fmt.Errorf("a bot takes hand-offs from at most %d bots", MaxBotWakes)
	}
	for i, w := range b.BotWakes {
		switch {
		case w.From == "":
			return errors.New("a hand-off rule needs the bot that hands off")
		case w.From == b.ID:
			return errors.New("a bot can't take hand-offs from itself")
		case slices.ContainsFunc(b.BotWakes[:i], func(o BotWake) bool { return o.From == w.From }):
			return errors.New("a bot has one hand-off rule for each sender")
		case strings.TrimSpace(w.About) == "" || len([]rune(w.About)) > MaxBotWakeAbout:
			return fmt.Errorf("say what is handed off in 1 to %d characters", MaxBotWakeAbout)
		case w.AnswerWithinHours < 1 || w.AnswerWithinHours > MaxAnswerWithinHour:
			return fmt.Errorf("an answer is due in 1 to %d hours", MaxAnswerWithinHour)
		}
	}
	return nil
}

// Taker is a bot that takes hand-offs from another, with what it takes.
type Taker struct {
	Bot   Bot
	About string
}

// TakersFrom are the bots with an enabled rule for hand-offs from bot from.
func (s *Store) TakersFrom(from string) ([]Taker, error) {
	all, err := s.Bots()
	if err != nil {
		return nil, err
	}
	var out []Taker
	for _, b := range all {
		for _, w := range b.BotWakes {
			if w.From == from && w.Enabled {
				out = append(out, Taker{b, w.About})
			}
		}
	}
	return out, nil
}

// dropRulesFrom removes the rules that take hand-offs from bot id, which is going.
func dropRulesFrom(q querier, id string) error {
	all, err := bots(q, `WHERE b.host = '' ORDER BY b.position`)
	if err != nil {
		return err
	}
	for _, b := range all {
		kept := slices.DeleteFunc(slices.Clone(b.BotWakes), func(w BotWake) bool { return w.From == id })
		if len(kept) == len(b.BotWakes) {
			continue
		}
		if _, err := q.Exec(`UPDATE bots SET bot_wakes = ? WHERE id = ?`, jsonBotWakes(kept), b.ID); err != nil {
			return err
		}
	}
	return nil
}
