package agent

import (
	"crypto/sha256"
	"strings"

	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

// ChangeProvider is distinct from /clear and /resume. The new process
// joins the existing timeline but starts with its own model and usage.
func (a *Agent) ChangeProvider(provider, model, account string) {
	a.update(false, func() {
		a.provider, a.model, a.account = provider, model, account
		a.conversation, a.effort, a.switching, a.activity, a.lastError = "", "", "", "", ""
		a.goal = proto.Goal{}
		a.attached, a.failed, a.keepTimeline = true, false, false
		a.options = nil
		a.tokensUsed, a.contextWindow = 0, 0
		a.echo = nil
	})
}

type contextEcho struct {
	digest [32]byte
	text   string
	change proto.ContextChange
}

// ExpectContext lets the actual user item carry the handoff divider.
// An unrelated prompt or pasted history can never consume the replacement.
func (a *Agent) ExpectContext(sent, text string, change proto.ContextChange) {
	a.mu.Lock()
	defer a.mu.Unlock()
	a.echo = &contextEcho{sha256.Sum256([]byte(strings.TrimSpace(sent))), text, change}
}

func (a *Agent) contextEcho(e *timeline.Event) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.echo != nil && a.echo.digest == sha256.Sum256([]byte(strings.TrimSpace(e.Text))) {
		e.Text, e.ContextChange = a.echo.text, &a.echo.change
		a.echo = nil
	}
}
