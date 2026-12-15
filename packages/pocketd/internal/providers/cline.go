package providers

var Cline = Spec{
	ID:        "cline",
	Name:      "Cline",
	Transport: ACP,
	Efforts:   []string{},
	Plan:      true,
	Chat:      Chat{Interrupt: true, SendWhileWorking: true},
	Flags:     Flags{Model: "-m"},
	Args:      [3]string{"", "--id", ""},
	SignIn:    []string{"auth"},
	NotAgent: []string{"--acp", "auth", "config", "plugin", "skill", "connect", "mcp", "doctor", "history", "h", "hook", "schedule", "hub", "update",
		"version", "--kanban", "-h", "--help", "-V", "--version"},
}
