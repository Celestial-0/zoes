package automation

import (
	"strings"

	"pocketd/internal/proto"
)

// quietWord opens the reply of a run that found nothing to report.
const quietWord = "Quiet"

// QuietAsk is what a wake that reports only when it found something is told besides its prompt.
const QuietAsk = "Report only if you found something. If you found nothing, reply with one line that starts with “" + quietWord + ":” and says why, and nothing else."

// Prompt is what a run of a is told: its prompt, and for a wake that reports only when it found something, how to
// say it found nothing.
func Prompt(a proto.Automation) string {
	if !a.OnlyWhenFound {
		return a.Prompt
	}
	return a.Prompt + "\n\n" + QuietAsk
}

// Quiet is whether a run's last reply says it found nothing, and the reason it gives.
func Quiet(reply string) (bool, string) {
	reply = strings.TrimSpace(reply)
	if len(reply) < len(quietWord) || !strings.EqualFold(reply[:len(quietWord)], quietWord) {
		return false, ""
	}
	rest := reply[len(quietWord):]
	if rest != "" && rest[0] != ':' {
		return false, ""
	}
	return true, strings.TrimSpace(strings.TrimPrefix(rest, ":"))
}
