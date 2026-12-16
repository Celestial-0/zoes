package proto

const CapContext = "chat-handoff.v1"

func init() { ServerCaps = append(ServerCaps, CapContext) }

// ChatHandoff is part of one identified prompt, never a change to the
// defaults for the session. An empty edited Context deliberately sends none.
type ChatHandoff struct {
	Provider string `json:"provider"`
	Model    string `json:"model"`
	Revision string `json:"revision"`
	Context  string `json:"context"`
}

type ContextPreview struct {
	Revision string `json:"revision"`
	Context  string `json:"context"`
	Account  string `json:"account"`
	Resume   bool   `json:"resume"`
	Included int    `json:"included"`
	Omitted  int    `json:"omitted"`
	Clipped  int    `json:"clipped"`
	Limit    int    `json:"limit"`
	Redacted int    `json:"redacted"`
	Excluded int    `json:"excluded"`
}

// ContextChange goes on the prompt's echo. Never repeat the private context in a timeline.
type ContextChange struct {
	FromProvider string `json:"fromProvider"`
	ToProvider   string `json:"toProvider"`
	From         string `json:"from"`
	To           string `json:"to"`
	Edited       bool   `json:"edited,omitempty"`
	Resume       bool   `json:"resume,omitempty"`
	Bytes        int    `json:"bytes"`
}
